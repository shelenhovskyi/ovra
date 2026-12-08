# Moving the redesign from the board (B) to "List and one task" (C)

Status: approved by the owner 2026-12-01 23:19 UTC ("switch fully to
prototype C with your fixes"). This spec replaces the layout parts of
`redesign-board.md`; everything that spec says about the core, access levels,
review, Settings, tests, test speed and the switch-and-delete phases still
holds unless a row below says otherwise. Decisions: ADR 0020 (amended: the
list is home), ADR 0019, ADR 0022.

- **Reference prototype:** `redesign-2026-12/concept-c-v3/index.html` in the
  project's shared files, outside the repository (screenshots in
  `concept-c-v3/shots/`; the concept's own notes: `concept-c/NOTES.md`).
  Where the prototype and this spec differ, this spec wins.
- **Owner's Mac is off (since 2026-12-01 23:20 UTC).** Every UI result comes
  with screenshots from fresh `main`, dark and light, fake agent, at
  1440x900 (plus 1100x700 when the layout changes). Never ask the owner to
  build or run anything until he says he is back.

## 1. What C is (the target)

One window, two fixed places and an optional third:

1. **List (left, fixed width).** Top: the pinned **Coordinator** row (its own
   icon, "Coordinator", a quiet status line: "Tell it what to do", "Draft
   kept"; unread replies a dot on its badge, owner 2026-12-08; `Mod+N` hint). Below: the warm group **Needs
   you** (tasks that wait, and parents with a part that waits; state words
   in the warm colour), then **Other tasks** in a stable order (newest
   first, never re-sorted). A split task shows only the parts that wait plus
   "N more parts", all parts when it is selected. Bottom: Earlier tasks,
   Settings. No "New task" button, no All/Needs filter.
   Since 2026-12-06 (owner): a row is a glyph and the title only; the state
   word is in the tooltip and read to screen readers, as the glyph's shape
   says it and the open task's header shows it ("Starts after Keep" alone
   stays on the open row). Finished tasks of a block, one alone too (Kept,
   Discarded, No changes, Stopped; never Failed, never the open one, never a
   task a live one follows) fold into one "N done" row at the block's foot,
   which opens in place; each block remembers that. After a day (Settings >
   Agents) they go to Earlier tasks, a failed one once its last reply was
   seen (owner, 2026-12-07).
2. **Centre: exactly one thing.** Either the Coordinator page or one task.
   Fixed header (title, state in words, access chip, Stop), the conversation,
   a fixed dock at the bottom with the one next thing (type, answer, allow,
   decide on the result).
3. **Side (closed by default).** Changes, Files, Terminal, Preview,
   Activity; Task's copy / Your project; Side / Half / Full. Opens from the
   "Changes N" button in the header, from "Show changes" in the review dock,
   or a tab; remembered per task once the person opens it.

The **Coordinator page** is the conversation with the Coordinator: its
replies (it answers quick asks itself, `coordinator-answers.md`), the "Started …" lines, "While you were away" with a list of what
waits ("Asks you · Rate-limit the public API · Answer"), and the new-task box
as its dock. It never shows a commit form unless the person opens the side.
`Mod+N` anywhere opens a small "Tell the Coordinator" box over the current
task; the person stays where they are, the answer lands in the Coordinator
conversation and the row shows a dot. The app opens on the
Coordinator.

**Review rules carried over from B:** Keep acts at once, "Show changes"
beside it until the changes were on screen (owner, 2026-12-03, was "Show
changes" first; Undo takes a Keep back, and a change to git's own settings
is said in the bar until then); for big changes the read count ("4 of 30
read"); the Done / Checked / Left for you summary; Discard alone on the far
left, Ask for changes and Keep on the right; a decided task stays where it is
until the person leaves it ("settle in place"); "From your message" link
from a task back to the Coordinator conversation. Selected tabs and segments
have no blue underline.

## 2. What stays from the board work on `main`

| Stays                                                                             | Where                                                                                          | Notes                                                                                   |
| --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Core: access levels, full access, `agents.rename`, archive rules, activity, times | `crates/`                                                                                      | Unchanged. ADR 0019 stays.                                                              |
| The access UI                                                                     | `ui/src/access/`                                                                               | Chip moves into the task header and the Coordinator header.                             |
| Needs list and count, Next (`Mod+J`)                                              | `ui/src/needs/`                                                                                | Same queue; draws the list's warm group and the title-bar button.                       |
| Review tab model and parts                                                        | `ui/src/review/`                                                                               | Becomes the side's Changes tab plus the dock's decision bar.                            |
| Task model and its parts                                                          | `ui/src/task/` (`open-task.svelte.ts`, Conversation, footer boxes, Rail parts)                 | Conversation and footer move from the sheet into the centre; the boxes become the dock. |
| Code sheet pieces                                                                 | `ui/src/code/`                                                                                 | Become the side's Files and Terminal tabs and the "whole project" view.                 |
| Settings (five groups), first run, phone                                          | `ui/src/settings/`, `ui/src/start/`, `ui/src/mobile/`                                          | Unchanged.                                                                              |
| Kit, tokens, keys, commands                                                       | `ui/src/kit/`, `theme.css`, `ui/src/keys/`                                                     | Add one token for the Coordinator row tint if needed; drop `sheet.hide_board`.          |
| Top bar                                                                           | `ui/src/shell/TopBar.svelte`                                                                   | Same pieces; "Board / Code" switch goes.                                                |
| Home models that are not layout                                                   | `home/archive.ts`, `home/new-task.svelte.ts`, `home/past.svelte.ts`, `home/hand-off.svelte.ts` | Archive and new-task logic reused by the list and the Coordinator box.                  |

## 3. What is redone

| Redone                                   | Today                                                               | Becomes                                                                                                                                                                              |
| ---------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Window layout                            | `shell/BoardShell.svelte` (three columns + sheet)                   | `shell/ListShell.svelte`: list, centre, side; same stores, same switch in `which.ts` ("board" value renamed "new")                                                                   |
| Board                                    | `home/Board.svelte`, `Card.svelte`, `columns.svelte.ts`, `cards.ts` | `list/List.svelte`, `list/Row.svelte`, `list/groups.ts` (pure: Needs you group, other tasks, folded parts, fold after a day); `cards.ts` status words reused                         |
| Coordinator field                        | `home/Composer.svelte`                                              | `coordinator/Page.svelte` (conversation + dock), `coordinator/QuickBox.svelte` (`Mod+N` box), `coordinator/thread.svelte.ts` (the conversation, unread count, "while you were away") |
| Sheet frame                              | `sheet/Sheet.svelte`, `SheetHost.svelte`, `memory.svelte.ts`        | `centre/Centre.svelte` (header, scroll, dock) + `side/Side.svelte` (tabs, scope, width); per-task memory keeps tab, side open, width, scroll                                         |
| Earlier tasks                            | `home/Earlier.svelte` (sheet)                                       | Same content in the centre, grouped by day, with search                                                                                                                              |
| e2e and UX scripts written for the board | `tests/e2e/*board*`, `tests/e2e/ux/`                                | Rewritten against the list (phase 3 below)                                                                                                                                           |

**Core gap to check first (C0):** the Coordinator conversation must be a
real, persisted thread in the core (today the Coordinator is a session per
task plus the orchestration). If the core has no "coordinator thread" per
project, C0 adds it: protocol `coordinator.*` (history, read, unread; sent
with `orchestration.start`), kept with the orchestration state in
`SessionStore`. This is a cross-crate API change other areas depend on, so
it lands first and goes through the reviewer if it touches policy.

## 4. Steps

Sizes as in `redesign-board.md` (S up to about 150 changed lines, M up to
about 400). Every step: tests with it, `just test && just e2e && just lint`,
rebase, screenshots dark and light in the thread's reply.

### Phase C0: freeze and seams (one agent, in order)

| Id   | Title                                   | Done when                                                                                                                                                                                                                                                                                                                                                                                        | Size |
| ---- | --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- |
| C0-1 | Freeze board-only work                  | Coordinator stops threads that only polish the board layout (columns, cards, composer, sheet frame); fixes in kept areas go on                                                                                                                                                                                                                                                                   | -    |
| C0-2 | This plan and the prototype in the repo | `docs/specs/redesign-list.md` from this file; `redesign-board.md` gets a first line "Layout superseded by redesign-list.md"; ADR 0020 (if it names the board) amended                                                                                                                                                                                                                            | S    |
| C0-3 | Coordinator thread in the core          | Done: `protocol/coordinator.rs` + `.ts` twin: `coordinator.history` (lines and unread), `coordinator.read`, event `coordinator.message`; a message is sent with `orchestration.start` and `from_coordinator`, which adds the person's line and a `started` or `not_started` line that names it (`reply_to`); kept per project in the orchestration state (no new store or fake); insta snapshots | M    |
| C0-4 | Workspace place                         | `workspace.svelte.ts`: `selected` = `"coordinator"` or a session id; `side` state per selection; `openTask`, `openCoordinator`, `toggleSide`; old `place`/sheet API kept until phase C3                                                                                                                                                                                                          | S    |
| C0-5 | Keys                                    | `Mod+N` = quick box, `Mod+J` = next waiting, `Mod+K` palette, `Mod+,` Settings, `Esc` closes the innermost (box, side width, side); `sheet.hide_board` and `view.board_or_code` go with the board in phase C3, as it stays usable until then                                                                                                                                                     | S    |

### Phase C1: parallel tracks (start when C0 is in)

| Track                | Owns                                      | Done when                                                                                                                                                                                                                                                               | Size |
| -------------------- | ----------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| L (list)             | `ui/src/list/`                            | Pinned Coordinator row with status; warm Needs you group (from `needs/`); other tasks in stable order; folded parts; kept/discarded older than a day go to Earlier; keyboard (arrows, Enter) and `aria-current`; 25 tasks at 1280x720 fit or scroll without moving rows | M x2 |
| P (Coordinator page) | `ui/src/coordinator/`                     | Conversation from C0-3, "while you were away" with the waiting list, new-task box as dock (reuses `home/new-task.svelte.ts` options), `Mod+N` quick box over a task, unread count on the row                                                                            | M x2 |
| CT (centre and task) | `ui/src/centre/`, moves from `task/`      | Header (title, state, access chip, Stop, "Changes N"), conversation, dock with the boxes from `task/footer.ts`; "From your message" link to the Coordinator page; settle in place after a decision                                                                      | M x2 |
| SD (side)            | `ui/src/side/`, reuses `review/`, `code/` | Closed by default; tabs Changes, Files, Terminal, Preview, Activity; Task's copy / Your project; Side / Half / Full laid over the window, not re-laid; read count; per-task memory                                                                                      | M x2 |
| R2 (review dock)     | `ui/src/review/`                          | Decision bar in the dock: Discard far left; Ask for changes and Keep right; Keep off until changes were shown; big changes show "N of M read"                                                                                                                           | S    |
| W (window shell)     | `ui/src/shell/`                           | `ListShell.svelte` mounts list, centre, side, Settings, palette, notifications; top bar without the Board/Code switch; tabs/segments without underline; app opens on the Coordinator                                                                                    | M    |

Tracks run together; seams: W owns the slots, the others fill them; L and P
share only the row status (P exports `unread`, L draws it); CT and SD share
"Changes N" (SD exports the count).

### Phase C2: join and check (as I1–I4 of the board plan)

| Id  | Title                | Done when                                                                                                                                                               |
| --- | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| J1  | Join                 | A full task runs end to end in the new layout with the fake agent: send from the Coordinator, part waits, approve, review, keep, Undo                                   |
| J2  | Parity walk          | Every row of `redesign-board.md` section 5 tried in the new layout; each miss a small fix in its area                                                                   |
| J3  | Harsh data and sizes | `tests/e2e/ux/` script against the list: 25 tasks, 90-character titles, 80 files in 3 repositories, 1440, 1280, 1100, both themes; nothing overflows, overlaps or moves |
| J4  | Accessibility        | Landmarks (list nav, centre main, side aside), live region for "Started", focus returns, forced colours, axe in e2e                                                     |
| J5  | Owner's look         | Screenshot set of every screen of the prototype, from `main`, both themes; owner's Mac pass only when he is back                                                        |

### Phase C3 and C4: switch and delete

As phases 3 and 4 of `redesign-board.md`, with these changes: the e2e swap
targets the list; X1 (new layout becomes the default) needs the owner's yes
from screenshots; phase 4 also deletes `home/Board.svelte`, `Card.svelte`,
`columns.svelte.ts`, `Composer.svelte`, `sheet/` and `BoardShell.svelte`.

Status, 2026-12-02: X1 done on the owner's word (the list window is the only
one, a stored old choice is ignored); the classic window, the board and
their files and tests are deleted, with the focus mode, the main-view and
layout stores, the task sheet and the board-only Settings pages.
`sheet/Sheet.svelte` stays as a plain frame for Earlier tasks and the small
views (`shell/ViewFrame.svelte`).

## 5. What can run in parallel

- C0: one agent (C0-3 can run beside C0-2 and C0-5 if one agent owns the core).
- C1: six agents (L, P, CT, SD, R2, W), one area each; R2 is small and can
  join SD.
- C2: J2, J3, J4 together after J1.
- Kept areas (access, settings, start, phone, core work already in flight)
  carry on during C0 and C1; their UI entry points move to the centre and
  side in J1.

## 6. Risks

| Risk                                                                   | What we do                                                                                                                              |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| The Coordinator is still hard to find or feels secondary inside a task | Pinned row with status and `Mod+N` box; J5 asks the owner two things from screenshots: "where is the Coordinator", "what waits for you" |
| Waiting things lose the at-a-glance view B had                         | Warm Needs you group at the top, warm state words, title-bar count, Next; J3 checks it with 25 tasks                                    |
| Three panes are noisy at 1280                                          | Side closed by default, Coordinator page never opens it by itself, 1100 hides the side                                                  |
| Core has no persisted Coordinator thread                               | C0-3 first; if it grows past M it gets its own short spec and the owner's yes (cross-crate API)                                         |
| Work done for the board is thrown away                                 | Only layout files are redone (section 3); models, core, access, review, Settings stay                                                   |
| e2e budget                                                             | Same rule as before: swap, do not add; `just e2e-budget` per commit                                                                     |
| UI test budget (10 s CPU, nearly full)                                 | One mount test per new component; pure logic in `list/groups.ts`, `coordinator/thread.svelte.ts`                                        |
| Owner away from his Mac                                                | Screenshots from `main` in every UI reply (top of this file)                                                                            |
