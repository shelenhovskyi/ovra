> Layout superseded by `redesign-list.md` (owner, 2026-12-01 23:19 UTC):
> the window is a list and one task, not a board. The core, access,
> review, Settings, test and phase rules below still hold.

# Rebuilding Ovra's UI as the "Calm board" (implementation plan)

Status: approved by the owner 2026-12-01. The owner chose concept B, "Calm
board", that day, and approved this plan with every recommended decision of
section 7, the three security ones (D1, D2, D10) included.
Written against `origin/main` at `471b547` (2026-12-01 17:23 UTC).
Decisions: ADR 0019 (access levels; a draft until the independent reviewer's
verdict), ADR 0020 (the board is home), ADR 0022 (one "needs you" list).
Supersedes `tasks-window.md`, `task-view.md` and `focus-mode.md`.

The mockup of concept B (`concept-b/index.html`, whose last screen is the
map of where everything lives, and `concept-b/NOTES.md`), the brief, the
feature inventory (`inventory.md`), the round rules and the critiques are
kept outside the repository, in the project's shared files (folder
`ovra/redesign-2026-12/`). What implementers need from there is inlined
here: the binding rules of rounds 2 and 3 (Appendices A and B) and the
access model (Appendix C). Where this spec says "ROUND-2", "ROUND-3", "the
safety critique" or "NOTES.md", it means those files; the appendices are
enough to build from.

Read first, in this order: `CLAUDE.md`; this spec with its appendices;
ADR 0019, 0020 and 0022; `docs/specs/unsandboxed-rules.md`;
`docs/design/tokens.md`.

Words used here: **board** is the new home screen (three columns of cards).
In code the word "board" is already taken by the task board of ADR 0012
(`ui/src/board/`, protocol `board.*`: claims and questions between the agents
of one task). So the new home lives in `ui/src/home/`, and this plan says
"task board" for the old meaning.

---

## 1. Goal, non-goals, kept, deleted

### Goal

One window with three places and nothing else:

1. **The board**: columns Needs you, Working, Finished. A task is a card.
   The Coordinator field sits bottom left.
2. **A sheet over the board**: a task (tabs Conversation, Review, Code), the
   whole project's code, earlier tasks, or one of the small views (activity
   log, skills and tools, servers). It covers Working and Finished; the
   Needs you column stays where it is.
3. **The Settings window**: General, Access, Agents, Extras, Devices.

Every feature of the inventory (`inventory.md` in the shared files) keeps a
place (section 5).
The app stays usable on `main` after every phase. There is no long-lived
branch: the new UI grows beside the old one behind one temporary switch
(S1), and the old one is removed in phase 4.

### Non-goals

- No new visual style: "Ovra Quiet" tokens stay. Two token additions only (P0-3).
- No drag and drop of cards, no user-made columns, no sorting controls.
- No change to the phone's limits (ADR 0014), to the Claude CLI rules
  (ADR 0006) or to how copies, Keep and Discard work in the core.
- No translation layer. No new crate.
- The macOS sandbox itself is not part of this plan.
- "Later" items of section 3 are not needed to switch the old UI off.

### Kept and reused (do not rewrite)

| Kept                                            | Files                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Transport, protocol types                       | `ui/src/lib/`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Session, approval, review and task-board stores | `agents/sessions.svelte.ts`, `approvals/queue.svelte.ts`, `inbox/reviews.svelte.ts`, `board/boards.svelte.ts`                                                                                                                                                                                                                                                                                                                                                                                                 |
| Conversation parts                              | `agents/Transcript.svelte`, `AgentText.svelte`, `LiveActivity.svelte`, `ContextInput.svelte`, `SlashMenu.svelte`, `QueuedMessages.svelte`, `SideAnswers.svelte`, `PlanBar.svelte`, `Passport.svelte`, `AgentScreen.svelte`, `WorkerSetup.svelte`, `Leftovers.svelte`, `ItemTasks.svelte` and the pure modules beside them (`steps.ts`, `summary.ts`, `stuck.ts`, `checkpoints.ts`, `slash.ts`, `attach.ts`, `context.svelte.ts`, `task-mode.ts`, `archive.svelte.ts`, `errors.ts`, `links.ts`, `markdown.ts`) |
| Approval models                                 | `approvals/describe.ts`, `body.ts`, `scope.ts`, `claude-calls.ts`                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Review models and diff parts                    | `inbox/hunks.ts`, `risk.ts`, `steps.ts`, `behind.ts`, `after-keep.ts`, `task-decision.ts`, `pull-request.ts`, `protected.svelte.ts`, `repos.ts`, `look-closer.ts`, `explain*.ts`, `second-opinion.ts`, `shots.ts`; `HunkDiff.svelte`, `MiniDiff.svelte`, `PrDialog.svelte`, `PrPanel.svelte`, `SecondOpinion.svelte`, `ExplainCard.svelte`, `AgentShots.svelte`, `LookCloser.svelte`, `BehindNotice.svelte`                                                                                                   |
| Access models                                   | `policy/policy.svelte.ts`, `rules.ts`, `folders.ts`, `levels.ts` (reworded), `PolicyPanel.svelte` (becomes "All rules"), `settings/FoldersPane.svelte`, `settings/sandbox.ts`                                                                                                                                                                                                                                                                                                                                 |
| Code                                            | all of `tree/`, `editor/`, `viewers/`, `search/`, `git/`, `terminal/`, `lsp/`; `shell/EditorGroup.svelte`                                                                                                                                                                                                                                                                                                                                                                                                     |
| Other areas as they are                         | `palette/`, `keys/`, `menu/`, `notify/`, `power/`, `audit/`, `catalog/`, `browser/`, `servers/`, `schedules/`, `machines/`, `remote/`, `network/`, `history/` (model and rows), `mobile/`                                                                                                                                                                                                                                                                                                                     |
| Settings fields and panes                       | every `settings/*Field.svelte`, `AgentsPane`, `EditorPane`, `SetupPane`, `TrustPane`, `ProviderCard` (re-grouped, not rewritten)                                                                                                                                                                                                                                                                                                                                                                              |
| Shell helpers                                   | `shell/context.ts`, `Icon.svelte`, `icons.ts`, `file-icons/`, `ProjectSwitcher.svelte`, `last-project.ts`, `open-folder.ts`, `theme.css`, `tips.ts`, `menu.ts`; `focus/away.svelte.ts` (moves to `home/`)                                                                                                                                                                                                                                                                                                     |
| Core                                            | everything; changes are additions (section 3)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |

### Deleted in phase 4

`shell/Shell.svelte` (1299 lines), `Rail.svelte`, `Splitter.svelte`,
`layout.svelte.ts`, `ViewFrame.svelte`, `main-view.svelte.ts`,
`TitleBar.svelte`, `EmptyState.svelte`; `focus/` (except `away`);
`agents/AgentsPanel.svelte` (3348 lines) with its 13 `AgentsPanel.*.test.ts`
files, `Attention.svelte`, `FirstSteps.svelte`, `TaskSummary.svelte`,
`rows.ts`, `reveal.svelte.ts`; `approvals/Approvals.svelte` (1739 lines) and
`place.svelte.ts`; `inbox/Inbox.svelte` (1784 lines), `InboxButton.svelte`,
`TaskDecision.svelte`, `AfterKeep.svelte`, `AfterUndo.svelte`, `StepScope.svelte`,
`keys.ts`; `board/Board.svelte`; `servers/ServersDock.svelte` and `dock.svelte.ts`;
`editor/ProblemsDock.svelte`; `settings/SafetyPane.svelte`; the status bar;
the bare-letter review keys; the commands "Swap side panels", "Reset
layout", "Show or hide Agents"; the specs `tasks-window.md`, `task-view.md`
and `focus-mode.md` get a first line "Superseded by redesign-board.md".

---

## 2. Target structure

### 2.1 Areas (`ui/src/`), one owner track each

| Area            | New or kept             | Holds                                                                                                                                                                                              | Track   |
| --------------- | ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| `kit/`          | grows                   | status words and glyphs, buttons, `ResultLine`, `Announcer` (live region), `Popover`, `Cut` (cut text with a tooltip)                                                                              | phase 0 |
| `shell/`        | rewritten small         | `BoardShell.svelte` (mounts stores, top bar, board, sheet, Settings, palette, notifications), `TopBar.svelte`, `which.ts` (the temporary switch), `workspace.svelte.ts`, connection pages          | S       |
| `sheet/`        | new                     | `Sheet.svelte` (sticky header, tabs, body, sticky footer, Hide board, Close), focus and inert rules, per-task memory (tab, hidden board, scroll, open file)                                        | S       |
| `home/`         | new                     | the board: `cards.ts`, `columns.svelte.ts`, `Board.svelte`, `Card.svelte`, `Composer.svelte` (the Coordinator field), `Started.svelte`, `Earlier.svelte`, `away.svelte.ts`                         | H       |
| `task/`         | new                     | the task sheet: `open-task.svelte.ts` (taken out of `AgentsPanel`), `Conversation.svelte`, `TaskHeader.svelte`, `footer.ts` and its boxes, `Rail.svelte` (Steps and Parts)                         | T       |
| `needs/`        | new                     | `queue.ts` (the one "needs you" list and count), `NeedsButton.svelte`, `NeedsList.svelte`, `Next.svelte`                                                                                           | N       |
| `approvals/`    | kept, one new component | `ApprovalBox.svelte` replaces `Approvals.svelte`                                                                                                                                                   | N       |
| `review/`       | new                     | `model.ts`, `ReviewTab.svelte`, `FilePane.svelte`, `Summary.svelte`, `DecisionBar.svelte`, `read.svelte.ts`; in phase 4 the kept files of `inbox/` move here and `inbox/` goes                     | R       |
| `access/`       | new                     | `AccessChip.svelte`, `AccessMenu.svelte`, `RiskBox.svelte`, `words.ts` (every sentence of the access model, in one file), `Loosened.svelte` (top-bar "1 task with full access"), `DidAlone.svelte` | A       |
| `policy/`       | kept                    | stores and rule helpers; owned by track A                                                                                                                                                          | A       |
| `code/`         | new                     | `CodeSheet.svelte` (project), `TaskCode.svelte` (a task's Code tab); composes `tree/`, `editor/`, `search/`, `git/`, `terminal/`                                                                   | K       |
| `settings/`     | re-grouped              | five groups; `AccessPane.svelte`, `ExtrasPane.svelte`, `GeneralPane.svelte`, `DevicesPane.svelte`                                                                                                  | G       |
| `start/`        | new                     | first run in three steps; reuses `tree/ProjectList`, `FolderBrowser`, `agents/setup/`, `settings/setup-check.ts`                                                                                   | G       |
| `mobile/`       | kept                    | status words and the count only                                                                                                                                                                    | G       |
| all other areas | kept                    | unchanged; each gets at most a small "opens in a sheet" change from its own track row in section 4                                                                                                 | -       |

Rules for every new file:

- A rune module must not share its name with a component in the same folder
  (`ui/src/module-names.test.ts`): `columns.svelte.ts`, never `board.svelte.ts`
  beside `Board.svelte`.
- Spacing only from tokens. `scripts/check_spacing.py` counts px values per
  file against `scripts/spacing-baseline.json`; new files must add none.
- State lives in a plain `.ts` or `.svelte.ts` module with its own tests; a
  component only draws it. At most one mount test per component (test speed).
- Panels get the transport and workspace from `useOvra()`.

### 2.2 The three places

- **Top bar** (always): project name and its menu; "Needs you · N";
  "Search or run" (the palette, `Mod+K`); the access chip ("New tasks: Edit
  files", or the loosened line); Code; Settings.
- **Board**: three columns, each scrolls on its own. Cards: two lines plus a
  state line; a parent card lists its parts. Finished shows four cards and
  "Earlier tasks". The Coordinator field is fixed at the bottom of column 1;
  click or `Mod+N` opens the same composer upward in the same place, as wide
  as the column.
- **Sheet**: starts at the left edge of column 2 and ends at the window's
  right edge; "Hide board" gives it the whole window (remembered per task).
  Header and footer never scroll. Everything the person must act on is in
  the footer. A Code sheet opened from a task returns to that task on Close.
- **Settings**: the only modal window. It traps Tab; the rest is inert.

### 2.3 State on the UI side

- **`Workspace`** (hot spot, P0-5) gains `place`:
  `{ sheet: SheetTarget | null; settings: SettingsGroup | null }` with
  `SheetTarget = { kind: "task"; session: SessionId; tab: "conversation" | "review" | "code" | "preview" | "terminal"; part?: SessionId } | { kind: "code" } | { kind: "earlier" } | { kind: "view"; name: "audit" | "catalog" | "servers" }`,
  plus `openSheet(target)`, `closeSheet()` and one `back` target (a task under
  a Code sheet). The editor fields (`openPath`, `mode`, `group`, `other`,
  `reveal`, `gitDiff`, `sidebar`) stay for the Code sheet. `MainView` and the
  dock layout go in phase 4.
- **Sheet memory** (`sheet/memory.svelte.ts`): per task its tab, "Hide
  board", transcript scroll, review file and diff scroll, open code file.
  Opening and closing a popover, the composer, Settings or the sheet never
  resets these (ROUND-3 rule 3).
- **Cards** (`home/cards.ts`, pure): from `SessionInfo`, `orchestration.Task`,
  `ReviewItem`, task-board questions and pending approvals to
  `{ id, title, word, line, since, parts, repos, access, column }`. `word` is
  one of: Working, Asks you, Wants approval, Ready for review, Check failed,
  Setup failed, Kept, Discarded, No changes, Stopped, Queued (and Starting). `column` is the true column.
- **Columns** (`home/columns.svelte.ts`): the state machine of section 6.2.
  It keeps `shown` (the column a card is drawn in) apart from `column` (the
  true one). A card whose two differ is **settled**: drawn where it was,
  grey, with "Answered · moves to Working when you leave". Counts use
  `column` only. `tidy()` sets `shown = column`.
- **Needs you** (`needs/queue.ts`, pure): one ordered list of everything that
  waits, from the same stores. Kinds, in walk order: approval (tool call,
  push, key, site, helper agent), question (a part's question, a plan to
  approve, a project's own agent settings to look at), failed (task failed,
  setup failed, signed out, check failed, pull-request check failed), review.
  The count in the top bar, the column header, the phone and the window
  title are all `queue.length`.
- Stores stay one per transport (`approvalQueue(transport)` and friends);
  the new shell mounts the same ones as the old, so both UIs can run from
  one build during phases 1 to 3.

---

## 3. What the core must add or change

"v1" means needed before the old UI is switched off. "Security" means the
change needs the independent reviewer's verdict before it lands
(`.claude/agents/reviewer.md`). "Owner" means it weakens security or changes
the architecture and needs the owner's yes first.

### 3.1 What already exists (do not build again)

- Three levels as two switches: `Policy.quiet`, `Policy.ask_commands`
  (ADR 0015), shown as "Ask me first / Ask before commands / Work on its own".
- `Policy.unsandboxed` (landed 2026-12-01): rules, Always allow and quiet
  reads count without a sandbox. Read-only commands are recognised by a
  parser (`crates/core/src/policy/reads.rs`).
- Folders outside the project at three levels (landed 2026-12-01):
  `policy/folders.rs`, pseudo-tools `ReadFolder` and `WriteFolder`,
  `settings/FoldersPane.svelte`, "Always allow reading <folder>".
- Always allow: `PermissionRequest.always`, `PolicyRule.exact`,
  `PolicyRule.from_approval`; removing a rule is `policy.set` with `expected`.
- Line comments (`review.comment` with `lines`), Undo for Keep, Discard and
  hunks (`review.undo_keep`, `undo_reject`, `undo_discard`), the check before
  review (`ReviewCheck`), "main moved" (`review.update`), the three-line
  summary (`agents/summary.ts`), per-file explanations on request (`inbox/explain.ts`).
- Coordinator and workers (`orchestration.start` without `solo`), parts and
  their states (`Task.workers`), questions to the person (`board.answer`).
- Earlier tasks with search (`agents.history`), checkpoints, side questions,
  plan first, attempts, several repositories for one solo worker (ADR 0018).
- The activity log with who decided each call (`audit.list`, `DecidedBy`).

### 3.2 Changes, by protocol domain

| Id   | Domain                              | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | When                                                                                        | Security                 | ADR                   |
| ---- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------- | ------------------------ | --------------------- |
| P0-7 | `permissions`, `review`, `agents`   | Times for "waiting 9 min": `PermissionRequest.asked_ms`, `ReviewItem.ready_ms`, `SessionInfo.status_since_ms` (task-board entries already have `at_ms`)                                                                                                                                                                                                                                                                                                                                                            | v1                                                                                          | no                       | -                     |
| P0-8 | `agents`                            | `SessionInfo.activity`: the tool call the session is on now, in shared terms (`ToolCall`), cleared at turn end. Today the UI derives it from the transcript (`agents/steps.ts` `liveStep`), so a card knows nothing after a reload                                                                                                                                                                                                                                                                                 | v1                                                                                          | no                       | -                     |
| P0-9 | `policy`, `agents`, `orchestration` | `AccessLevel` = `ask_first`, `edit_files`, `work_alone`, `full_access`. `Policy.new_tasks` (stored as today's two switches, so old data reads the same). `SessionInfo.access`. `access` on `orchestration.start` and `agents.start`. `agents.set_access { session, level, run_waiting }`. Types and storage only                                                                                                                                                                                                   | v1                                                                                          | yes                      | 0019                  |
| AC1  | `policy` (core)                     | A call is decided by its task's level, not the project's. A task's level holds for the coordinator and all its parts. `set_access` never answers a waiting request unless `run_waiting` names it. Refused from the phone (companion allowlist)                                                                                                                                                                                                                                                                     | v1                                                                                          | yes                      | 0019                  |
| AC2  | `policy` (core)                     | Reads inside the task's folders never ask at any level, where rules count (a trusted sandbox, or the opt-in). Today this holds only with quiet mode on                                                                                                                                                                                                                                                                                                                                                             | v1                                                                                          | yes                      | 0019                  |
| AC3  | `policy`                            | Split the opt-in: `Policy.unsandboxed` keeps meaning "levels count without a sandbox"; new `Policy.saved_answers` gates Always allow and `auto` rules without a sandbox. Stored `unsandboxed: true` reads as both. Needed because ROUND-3 rule 5 (Appendix B) makes Always allow its own opt-in (see 7, D10)                                                                                                                                                                                                       | v1                                                                                          | yes                      | 0019                  |
| AC4  | `policy`, `permissions`             | `PolicyRule.added_ms`; `PermissionRequest.always_refused` (why no Always allow: installs, changes data, network, interpreter, git write, delete); `PermissionRequest.always_prefix` (the prefix rule the menu may offer, made by the core, never by the UI)                                                                                                                                                                                                                                                        | v1                                                                                          | yes                      | -                     |
| AC5  | `policy`, `agents`, sandbox profile | **Full access**: every call is allowed except the "Always asks" list (keys and passwords; a push beyond the task's own branch; Ovra's rules and the agent's own settings). Folder rules the person made stricter still hold. The session runs outside the sandbox, as the person; on a computer with a sandbox the agent's process is restarted between turns to leave it. Per task and as a project default for new tasks; never from the phone; never on a remote machine. Audit entry for every change of level | v1.1 (may land before or after the switch; the chip shows only the levels the core reports) | yes, Owner               | 0019                  |
| AC6  | `policy` (core)                     | **Work alone without a sandbox** runs commands without asking (today `unsandboxed-rules.md` item 4 keeps commands asking)                                                                                                                                                                                                                                                                                                                                                                                          | v1.1, with AC5                                                                              | yes, Owner               | 0019, amends the spec |
| AC7  | `audit`                             | `audit.list` gets `session`, so "What it did without asking" is one request                                                                                                                                                                                                                                                                                                                                                                                                                                        | v1                                                                                          | no                       | -                     |
| O1   | `projects`, `orchestration`         | A project's repository list (other projects of the list, kept in the project's state), and a Coordinator that may give parts to them. Today: only a solo worker, at most three, opt-in                                                                                                                                                                                                                                                                                                                             | later                                                                                       | yes (sandbox work dirs)  | 0021, amends 0018     |
| O2   | `fs`, `search`                      | List and search a task's copy (today both take paths inside the project root only). Touches `crates/core/src/path.rs`                                                                                                                                                                                                                                                                                                                                                                                              | later                                                                                       | yes                      | -                     |
| R1   | `review`, `mcp-server`              | Files grouped by purpose with one sentence each, given by the agent with `request_review` (`crates/mcp-server/src/tools.json`)                                                                                                                                                                                                                                                                                                                                                                                     | later                                                                                       | yes, Owner (tool change) | -                     |
| R2   | `review`                            | Read marks per file kept by the core (v1 keeps them in the page)                                                                                                                                                                                                                                                                                                                                                                                                                                                   | later                                                                                       | no                       | -                     |
| R3   | `review`                            | "Checked" as every check command the agent ran, with results (v1: the project's check, plus commands found in the transcript)                                                                                                                                                                                                                                                                                                                                                                                      | later                                                                                       | no                       | -                     |
| R4   | `review`                            | "Outside its copy: nothing that it named" for a full-access task                                                                                                                                                                                                                                                                                                                                                                                                                                                   | with AC5                                                                                    | yes                      | 0019                  |
| G1   | `agents`                            | A normalised plan (`AgentMessage::Plan`) for the Steps rail; v1 reads Claude's to-do tool calls from the transcript and shows no rail for other agents                                                                                                                                                                                                                                                                                                                                                             | later                                                                                       | no                       | -                     |
| G2   | `agents`                            | "Don't stop for questions: choose the safest option and list the assumptions"                                                                                                                                                                                                                                                                                                                                                                                                                                      | later                                                                                       | yes                      | -                     |
| Q1   | new `needs` domain                  | The "needs you" list made by the core, so desktop, phone and notifications agree by construction. v1 computes it in the UI from one pure function shared with `mobile/`                                                                                                                                                                                                                                                                                                                                            | later                                                                                       | no                       | 0022                  |
| S1c  | `projects`                          | Sheet memory kept in `ProjectState` across restarts                                                                                                                                                                                                                                                                                                                                                                                                                                                                | later                                                                                       | no                       | -                     |

Not changed: `board`, `pr`, `git`, `terminals`, `servers`, `browser`,
`catalog`, `context`, `schedules`, `remote`, `ssh`, `power`, `resources`,
`setup`, `open`, `info`, `lsp`, `netproxy`, `secrets`.

### 3.3 ADRs

| ADR               | Title                                   | Does                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Needs                                                                      |
| ----------------- | --------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| 0019 (new)        | Access levels per task, and full access | Four levels per task with a project default; reads never ask; "Always asks" list; folder rules that survive full access; the two opt-ins; what each level may do without a sandbox; full access leaves the sandbox. **Amends ADR 0015** and `docs/specs/security.md`, `unsandboxed-rules.md`                                                                                                                                                                   | Owner: yes, 2026-12-01 (D1, D2, D10). A draft until the reviewer's verdict |
| 0020 (new)        | The board is home: three places         | Board, sheet, Settings; no Tasks/Code switch, no Reviews screen; cards settle in place; the temporary UI switch and when it goes; **Coordinator by default** for a new task, "Work in my folder" and "Research only" under More. **Amends ADR 0005** (direct mode stays, but is no longer the default way to start) and overrides decision D1 of 2026-11-25 ("no kanban board as main content"). Supersedes `tasks-window.md`, `task-view.md`, `focus-mode.md` | Owner: yes, 2026-12-01 (D3, D4, D9, D12). Accepted                         |
| 0021 (new, later) | A project holds several repositories    | Project-level repository list; the Coordinator picks; **amends ADR 0018** (which allows links only for a solo worker)                                                                                                                                                                                                                                                                                                                                          | Not written yet: a later phase (L1), with its own spec and the owner's yes |
| 0022 (new)        | One "needs you" list                    | What counts (approvals, questions, plans, failed things, reviews), its order, one count everywhere. **Amends ADR 0012 / `task-board.md`**: a part's question to the person is counted (still no sound)                                                                                                                                                                                                                                                         | Owner: yes, 2026-12-01 (D11). Accepted                                     |
| 0014              | Phone                                   | Unchanged: its never-list already holds "policies", and 0019 says that a change of access level is one                                                                                                                                                                                                                                                                                                                                                         | -                                                                          |

---

## 4. Sequence

Sizes: S up to about 150 changed lines, M up to about 400. Nothing is
larger; "M x2" means two commits. Every task: Conventional Commit, tests
with it, `just test && just e2e && just lint` before the push, rebase on
`main`. "Rev" marks security code that needs the reviewer.

### Phase 0: hot spots (one after another, each lands on `main` first)

| Id   | Title                                                     | Owns                                                                    | Done when                                                                                                                                                                                                                                                              | Size | Rev |
| ---- | --------------------------------------------------------- | ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- | --- |
| P0-1 | Spec and ADRs 0020, 0022 in the repo; ADR 0019 as a draft | `docs/`                                                                 | Files merged; owner's answers of section 7 recorded in them                                                                                                                                                                                                            | S    | -   |
| P0-2 | Status words                                              | `kit/status.ts`                                                         | The nine words, one glyph each, a pure `word(session, review, needs)`; old five words still exported for the old UI                                                                                                                                                    | S    | -   |
| P0-3 | Tokens                                                    | `shell/theme.css`, `docs/design/tokens.md`                              | `--btn`, `--btn-h` for the light theme (s3 on s1 is invisible there); `--waits` (the warm colour, alias of `--warn`, with the rule "only for what waits for you"); contrast test covers them                                                                           | S    | -   |
| P0-4 | Kit pieces                                                | `kit/`                                                                  | `ResultLine` (plain text, `tabindex=-1`, takes focus), `Announcer` (`aria-live=polite`), `Popover` (focus in, back on close, Esc closes the innermost, the rest inert), `Cut` (end or middle cut with `title`)                                                         | M    | -   |
| P0-5 | Workspace place                                           | `shell/workspace.svelte.ts`                                             | `place`, `SheetTarget`, `openSheet`, `closeSheet`, `back`; tests                                                                                                                                                                                                       | S    | -   |
| P0-6 | Commands and keys                                         | `keys/`                                                                 | Ids `needs.next` (`Mod+J`), `review.keep` (`Mod+Shift+K`), `review.next_file` / `prev_file` (`Alt+Down` / `Alt+Up`), `sheet.hide_board`, `sheet.close`; browser-safe stand-ins for `Mod+N` and `Mod+J` in `keys/shortcut.ts`; `Mod+N`, `Mod+K`, `Mod+,` keep their ids | S    | -   |
| P0-7 | Protocol: times                                           | `protocol/permissions.rs`, `review.rs`, `agents.rs` and the `.ts` twins | Fields filled by the core; snapshots updated                                                                                                                                                                                                                           | S    | -   |
| P0-8 | Protocol: activity                                        | `protocol/agents.rs`, `agents/state.rs`                                 | `SessionInfo.activity` set and cleared; `agents.status` carries it                                                                                                                                                                                                     | S    | -   |
| P0-9 | Protocol: access level                                    | `protocol/policy.rs`, `agents.rs`, `orchestration.rs`                   | Types, storage, echo; `Policy.new_tasks` maps to and from today's switches; no behaviour change yet                                                                                                                                                                    | S    | Rev |

### Phase 1: parallel tracks (start when phase 0 is in)

Eight tracks run at the same time: **H, S, T, N, R, A, K, G**. Inside a
track tasks go top to bottom unless "with" says otherwise. A track develops
each component against a `TestHost.svelte` with a fake transport, so it does
not wait for the shell; S1 and S3 land early so every track can see its work
through the switch (`just dev-headless`, palette: "Use the new board
(preview)").

**Track S: shell and sheet** (`shell/`, `sheet/`)

| Id  | Title                             | Depends  | Done when                                                                                                                                                                                                                                                    | Size |
| --- | --------------------------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- |
| S1  | The switch and an empty new shell | P0-5     | `shell/which.ts` reads one stored choice; `main.ts` mounts `BoardShell` or the old `Shell`; `BoardShell` mounts the same stores, palette, notifications, pairing prompt, link banner and Settings window as the old shell                                    | M    |
| S2  | Top bar                           | S1, P0-4 | Project menu (reuses `ProjectSwitcher`), slots for Needs you and the access chip, "Search or run" opens the palette, Code, Settings; a 50-character project name is cut and never reaches its neighbours at 1100, 1280, 1440                                 | M    |
| S3  | Sheet frame and memory            | S1, P0-4 | `Sheet.svelte` covers columns 2 and 3 exactly; column 1 does not move by a pixel (test with element boxes); Hide board; focus goes in and returns to the card; Esc closes the innermost thing only; covered things are inert; memory keeps tab, scroll, file | M    |
| S4  | Full-window states                | S1       | No project (start), connection lost, "Ovra was restarted": one sentence and one button each                                                                                                                                                                  | S    |
| S5  | Small views as sheets             | S3       | Activity log, Skills and tools, Servers open as sheets from the palette and from Settings rows; `MainView` is not used by the new shell                                                                                                                      | S    |

**Track H: the board** (`home/`)

| Id  | Title                                  | Depends          | Done when                                                                                                                                                                                                                                  | Size |
| --- | -------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- |
| H1  | Card model                             | P0-2, P0-7, P0-8 | `cards.ts` with a table test over every core state of inventory 2.1 and 2.3                                                                                                                                                                | M    |
| H2  | Column state machine                   | H1               | `columns.svelte.ts` passes the cases of 6.2                                                                                                                                                                                                | M    |
| H3  | Board, columns, cards                  | H2, P0-4         | Three columns with own scroll; two-line cards from 12 cards on; parent card with part rows; glyphs share one x; keyboard: arrows inside a column, Tab between columns, Enter opens; card menu Open, Stop, Rename, Archive; the empty board | M    |
| H4a | Coordinator field: start a task        | H3               | Click and `Mod+N` open the same composer; Start sends `orchestration.start`; reuses `ContextInput`, `@`, `/`, drop and paste; start blockers as one line with one button                                                                   | M    |
| H4b | Composer: repositories and More        | H4a              | "All of <project>" chip (hidden for a one-repository project); More: Work in my folder, Research only, agent, account, model, attempts, plan first (each shown only when it applies or is on in Extras)                                    | M    |
| H5  | "Started" line, agent count, away line | H4a              | The line stays until dismissed, shows the whole title, has Open, Undo, Dismiss; focus stays in the empty field; "3 of 3 agents" never exceeds the limit; on return after 10 minutes one line says what changed, and the board tidies       | S    |
| H6  | Earlier tasks                          | S3               | Sheet with search (reuses `history/`); a row opens the task in the sheet; Archive acts at once with Undo                                                                                                                                   | M    |

**Track T: the task sheet** (`task/`; reads `agents/`)

| Id  | Title                                                           | Depends   | Done when                                                                                                                                                                                                             | Size |
| --- | --------------------------------------------------------------- | --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| T1a | Open-task model: send, queue, side question, slash              | -         | `open-task.svelte.ts` taken out of `AgentsPanel.svelte` with the matching tests rewritten as model tests; `AgentsPanel` uses the model too (the old UI keeps working)                                                 | M    |
| T1b | Open-task model: stop, resume, interrupted, errors, checkpoints | T1a       | Same rule                                                                                                                                                                                                             | M    |
| T1c | Open-task model: parts, worker setup, research results          | T1b       | Same rule                                                                                                                                                                                                             | M    |
| T2  | Conversation tab                                                | T1a, S3   | Transcript in a 720 column, one fold per burst of work, a past command's output opens, live line with timer above the composer, one Send button, queued messages with remove, "jump to latest"                        | M    |
| T3  | Task header and More                                            | T2        | Title, state word with waiting time, repository tag, slots for the access chip and Next; More: Details, Rename, Archive, Terminal, Preview, What it did without asking, Upload and open a pull request                | M    |
| T4a | Footer model                                                    | T1b       | `footer.ts`: which box shows for each state (approval, question with options, plan, setup failed, error with Retry, signed out, Resume, research actions, decision bar, result line); every box has a reserved height | M    |
| T4b | Footer boxes                                                    | T4a, P0-4 | The boxes drawn; after any answer the same place holds a `ResultLine` that takes focus; no control sits where a decision button was                                                                                   | M    |
| T5  | Steps and Parts rail                                            | T2        | Rail at 1440 or with the board hidden; below that a header button "Parts · 2 of 3" opens the same list in a popover; a part opens in the same sheet                                                                   | S    |
| T6  | Preview and Terminal tabs                                       | T3        | The agent's browser, dev servers and the task terminal appear as a fourth tab while in use (hidden where the platform has none)                                                                                       | S    |

**Track N: needs you and approvals** (`needs/`, `approvals/`)

| Id  | Title                                | Depends       | Done when                                                                                                                                                                                                                                                | Size |
| --- | ------------------------------------ | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| N1  | The list                             | P0-7          | `queue.ts` with kinds, order, count, `next(after)` that never repeats, a frozen copy for the open popover; used by `mobile/` too                                                                                                                         | M    |
| N2a | Approval box                         | P0-4          | `ApprovalBox.svelte`: command, "The agent says: ...", one line why, Deny then Allow once; fixed height; keys `Mod+Enter` / `Mod+Backspace` only while focus is inside the box and not in a text field; result line                                       | M    |
| N2b | Approval box: Always allow and kinds | N2a, AC3, AC4 | "Always allow exactly this command in <repo>"; first-press opt-in line in reserved space; prefix rule in the menu and always named a prefix rule; "not offered" line; push, key, site and helper kinds; "x 3" for identical requests; "Change access..." | M    |
| N3  | Needs you button and list            | N1, N2a, S2   | Count in the top bar; the list answers an approval in place; rows keep place and height after an answer; rebuilt only on open; open file and scroll of the sheet behind are untouched                                                                    | M    |
| N4  | Next and reach                       | N1, S3        | "Next · N left" (`Mod+J`) focuses the card or box, never a destructive button; "Nothing else needs you." when done; the first waiting card is at most 3 Tab stops from the top                                                                           | S    |
| N5  | Notifications                        | N1            | `notify/` opens the task's sheet instead of Reviews; one place for Undo lines                                                                                                                                                                            | S    |

**Track R: review** (`review/`; reads `inbox/`)

| Id  | Title                    | Depends  | Done when                                                                                                                                                                                                                      | Size |
| --- | ------------------------ | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- |
| R1  | Review model             | -        | One review per task over its per-repository items; list: repository, then group (protected files first, then by risk), then file; generated files folded; read marks and "4 of 30 read"; the file and scroll last seen         | M    |
| R2  | Review tab and Summary   | R1, S3   | File list always visible, file name first, folder cut in the middle; Summary: What was done / Checked (commands and results) / Left for you; screenshots; "Look closer"                                                        | M    |
| R3  | File pane                | R2       | Sticky header; Previous / Next first, "Mark as read" of fixed width; `HunkDiff` reused; a click on a line number opens a comment, comments are drawn and counted; All changes / Last step                                      | M    |
| R4a | Decision bar             | R2, P0-4 | Keep / Ask for changes (multi-line, carries the comments) / Discard act at once; result line in place; Undo beside the state word in the header; "Keep adds these changes to your project (branch main). Nothing is uploaded." | M    |
| R4b | Decision bar: hard cases | R4a      | Failed check ("Ask the agent to fix it" primary, "Keep anyway" quiet); project changed ("Bring in project changes"); conflicts; not copied files; protected files need a tick; Keep for all repositories together              | M    |
| R5  | Under More               | R4a      | Pull request (reuses `PrDialog`, `PrPanel`), second opinion, explain, keep and commit, attempts side by side                                                                                                                   | M    |

**Track A: access** (core `crates/core/src/policy*`, UI `access/`, `policy/`)

| Id   | Title                                         | Depends                                                         | Done when                                                                                                                                                                                                                                                                      | Size | Rev        |
| ---- | --------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---- | ---------- |
| AC1  | Core: decide by the task's level              | P0-9                                                            | Table tests: level x sandbox x call kind (insta); a level change answers nothing by itself; phone refused                                                                                                                                                                      | M    | Rev        |
| AC2  | Core: reads never ask                         | AC1                                                             | The attack list of Appendix C.5 is a test table                                                                                                                                                                                                                                | S    | Rev        |
| AC3  | Core: `saved_answers`                         | P0-9                                                            | Old data reads as before; Always allow without a sandbox needs it                                                                                                                                                                                                              | S    | Rev        |
| AC4  | Core: rule date, refusal reason, prefix offer | AC3                                                             | Fields filled; prefix never offered for the excluded kinds                                                                                                                                                                                                                     | S    | Rev        |
| AC7  | Core: activity log by session                 | -                                                               | `audit.list` with `session`                                                                                                                                                                                                                                                    | S    | -          |
| AC5a | ADR 0019 final and spec for full access       | owner's yes (given 2026-12-01: D1, D2, D10), reviewer's verdict | Approved text                                                                                                                                                                                                                                                                  | S    | Rev        |
| AC5b | Core: full access decisions and "Always asks" | AC5a, AC1                                                       | Table tests; stricter folder rules hold                                                                                                                                                                                                                                        | M    | Rev        |
| AC5c | Core: full-access session outside the sandbox | AC5b                                                            | Restart between turns where a sandbox is on; audit; summary line R4                                                                                                                                                                                                            | M    | Rev        |
| AC6  | Core: Work alone without a sandbox            | AC5a                                                            | Commands run; tests                                                                                                                                                                                                                                                            | S    | Rev        |
| A1   | Chip, menu, words                             | P0-9, P0-4                                                      | `words.ts` holds every access sentence in both variants (sandbox on / none), with the ROUND-3 replacements; chip in the sheet header and the top bar; menu shows only levels the core offers                                                                                   | M    | Rev (copy) |
| A2   | Risk box                                      | A1                                                              | Second press for Work alone without a sandbox and for Full access; "...and run the 1 waiting command"; "...for every new task in <project>. Tasks that are already running keep their level."; stricter folder rules listed with Lift; Esc returns to the level that opened it | M    | Rev (copy) |
| A3a  | Settings > Access: levels, folders            | A1                                                              | "New tasks start with"; folder list = the project's repositories, extra folders, fixed last row "Everything else on this computer · Asks first" (reuses `folders.ts`)                                                                                                          | M    | -          |
| A3b  | Settings > Access: lists and More             | A3a, AC4                                                        | "Always asks, even with full access"; "Never asks about" with dates and "Prefix rule" marks, removable; "Saved answers on this computer"; All rules (`PolicyPanel`); More: Sites, Keys, Project's own agent settings (trust), Activity log                                     | M    | -          |
| A4   | What it did without asking                    | AC7                                                             | Per task, from the log                                                                                                                                                                                                                                                         | S    | -          |
| A5   | Loosened line in the top bar                  | A1, AC5b                                                        | "1 task with full access": a button that lists them, with Turn off and Stop all agents                                                                                                                                                                                         | S    | -          |

**Track K: code** (`code/`)

| Id  | Title                                 | Depends | Done when                                                                                                                                                                                                 | Size |
| --- | ------------------------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| K1a | Project Code sheet: panes             | S3      | Files / Search / Git (existing panels), the editor area (`EditorGroup`, see D8), a changed file opens its diff                                                                                            | M    |
| K1b | Project Code sheet: drawer and footer | K1a     | Terminal drawer (existing `Terminals`), file status, problem count, language-server button in the footer                                                                                                  | M    |
| K2  | A task's Code tab                     | S3, R1  | Changes (read-only, from the review's diff, switch between the task's repositories) and the file viewer; Files and Search of the copy wait for O2; footer: "Changes reach your project only through Keep" | M    |
| K3  | Staying in the task                   | K2, T2  | A link in an answer opens in the task's Code tab; "Ask in this task" from a selection; "Mention in a task" in the tree menu                                                                               | S    |
| K4  | Plain git words                       | -       | "Get changes", "Upload", "Open a pull request" with the git word in the tooltip (`git/`)                                                                                                                  | S    |

**Track G: Settings, first run, phone** (`settings/`, `start/`, `mobile/`)

| Id  | Title              | Depends  | Done when                                                                                                                                                                                                                                           | Size |
| --- | ------------------ | -------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| G1  | Five groups        | -        | `panes.svelte.ts` re-grouped: General, Access, Agents, Extras, Devices; search still finds every control; the old three groups stay for the old shell until phase 4                                                                                 | M    |
| G2  | Extras             | G1       | One switch per opt-in: usage numbers, what each session ran with, several attempts, model per task, templates, schedules (with its list), several repositories, second opinion, plan first, research agents, start in a terminal, code intelligence | M    |
| G3  | General            | G1       | Look, Notifications and power, Editor, Keyboard shortcuts, Servers (marked "this project"), Copies (leftover copies, setup of copies), Accessibility, About                                                                                         | M    |
| G4  | Agents and Devices | G1       | Agents: setup check, program path, accounts, agents at once, Skills and tools; Devices: Phone, Remote machines                                                                                                                                      | S    |
| G5  | First run          | S4       | Three steps: agent (names all three, says the person's own account is billed and Ovra does not bill; install help from the core's `InstallHint`, with Copy, opening without a layout jump), folder, first task typed in step 3                      | M    |
| G6  | Phone              | P0-2, N1 | The nine status words and the same count; nothing else                                                                                                                                                                                              | S    |

### Phase 2: join and check (2 to 3 tracks at once)

| Id  | Title                | Depends        | Done when                                                                                                                                                                                                                        | Size      |
| --- | -------------------- | -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------- |
| I1  | Fill the slots       | all of phase 1 | Chip, Needs you, Next, every sheet kind and footer box mounted in `BoardShell`; a full task runs end to end in the new UI with a fake agent                                                                                      | M         |
| I2  | Parity walk          | I1             | Every row of the table in section 5 is tried in the new UI; each miss is a small fix commit in its own area                                                                                                                      | S per fix |
| I3  | Harsh data and sizes | I1             | The mockup's measuring script, ported to `tests/e2e/ux/` (not in the e2e budget): 25 cards, 80 files in 3 repositories, 90-character titles, 400-character commands, 1100x700, both themes; nothing overflows, overlaps or moves | M         |
| I4  | Accessibility pass   | I1             | The checks of 6.4 pass                                                                                                                                                                                                           | M         |
| I5  | Mac pass             | I1             | The owner runs a Mac build through the checklist of 6.5                                                                                                                                                                          | -         |

### Phase 3: the switch (one track; the old UI is frozen: fixes only)

| Id       | Title                                                                                                                                                   | Done when                          | Size   |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- | ------ |
| E1 to E9 | Swap the e2e specs, one file per commit (table in 6.1); each commit deletes old tests and adds the new ones, and `just e2e-budget` stays under its line | 9 commits                          | M each |
| X1       | **The new board becomes the default**; the old UI stays reachable from the palette for this phase only                                                  | After I2 to I5 and the owner's yes | S      |

### Phase 4: remove the old UI (4 tracks at once, by area)

| Id  | Title                                                                                                                                                                                               | Size          |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------- |
| X2  | `shell/`: old `Shell`, `TitleBar`, `Rail`, `Splitter`, `layout`, `ViewFrame`, `main-view`, `focus/`, the switch itself                                                                              | M (deletions) |
| X3  | `agents/`: `AgentsPanel` and its tests, `Attention`, `FirstSteps`, `rows.ts` and the rest of the list in section 1                                                                                  | M (deletions) |
| X4  | `inbox/` to `review/`: delete `Inbox.svelte` and friends, move the kept files, rename nothing else                                                                                                  | M x2          |
| X5  | `approvals/`, `board/`, `servers/`, `editor/`, `settings/`: the files in section 1; old status words                                                                                                | M             |
| X6  | Docs and checks: `CLAUDE.md` layout list, `docs/architecture.md`, `docs/glossary.md` (board, sheet, the nine words, the level names), superseded specs, `spacing-baseline.json` lowered, knip clean | M             |

### Phase 5: later (each its own small spec; any order)

L1 project repository list (O1, ADR 0021) · L2 review grouped by purpose
(R1) · L3 plan from the core (G1) · L4 the list in the core (Q1) · L5 read
marks in the core (R2) · L6 "Don't stop for questions" (G2) · L7 list and
search a task's copy (O2) · L8 folder rules as sandbox write lists · L9
sheet memory across restarts.

### Who can run together

- Phase 0: one agent, nine small commits.
- Phase 1: eight agents, one per track. Track A has a core half (AC...) and a
  UI half (A...); two agents may split it. Cross-track needs are slots:
  S owns the slots, the other track owns what goes in.
- Phase 2: I3, I4 and the I2 fixes run together.
- Phase 3: one agent (the e2e budget is one shared number).
- Phase 4: X2 to X5 together, X6 last.

---

## 5. Where every feature area goes

Inventory section -> place in the new UI -> task. Opt-in extras are one
switch each under Settings > Extras (G2) and stay hidden until on.

| Inventory                                                                                       | Place                                                                                         | Task                   |
| ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ---------------------- |
| 1.1 Window frame: count, search or run, project switcher, Settings button                       | Top bar                                                                                       | S2, N3                 |
| 1.1 Tasks/Code switch, Reviews button, rail, panels, dock, status bar, floating request         | Gone; facts move to top bar, sheet footer, Code footer                                        | X2, K1b                |
| 1.1 Views as tabs (History, Audit log, Skills, Servers)                                         | Sheets                                                                                        | S5, H6                 |
| 1.1 Connection states, restart page                                                             | Full-window message                                                                           | S4                     |
| 1.1 Context menus, tooltips, status words, themes                                               | Kept; Look in Settings > General                                                              | P0-2, G3               |
| 1.2 Start screen, projects, folder browser, setup card                                          | First run; later the project menu                                                             | G5, S2                 |
| 1.2 Trust card                                                                                  | A question card in Needs you, once; Settings > Access > More                                  | N1, A3b                |
| 1.3 Task list, sections, row state, parts progress                                              | The board and its cards                                                                       | H1 to H3               |
| 1.3 New-task box, modes, pickers, `@`, `/`, drop, start blockers                                | Coordinator field and its More                                                                | H4a, H4b               |
| 1.3 Billing line, capacity, disk, resources                                                     | Extras > Usage numbers; the API-key warning always in Settings > Agents and once in Needs you | G2, N1                 |
| 1.3 Things to check                                                                             | Cards in Needs you                                                                            | N1                     |
| 1.3 Keep awake                                                                                  | Settings > General                                                                            | G3                     |
| 1.3 History, archive, interrupted banner                                                        | Earlier tasks; "Stopped" cards with Resume                                                    | H6, T4a                |
| 1.3 Leftover copies, worker setup                                                               | Settings > General > Copies; a failed setup is a Needs you card                               | G3, T4a                |
| 1.4 Header, details, passport                                                                   | Sheet header and More                                                                         | T3                     |
| 1.4 Transcript, steps, live activity, stuck hint, turn end, cost, errors, jump to latest        | Conversation tab                                                                              | T2                     |
| 1.4 Reply box, queued messages, side question                                                   | Sheet composer                                                                                | T2, T1a                |
| 1.4 Plan bar, resume, research results, items as tasks, Try it                                  | Sheet footer                                                                                  | T4a, T4b               |
| 1.4 Checkpoints ("Go back to here")                                                             | Under each of the person's messages, Undo line                                                | T1b, T2                |
| 1.4 Conversation/Board tabs of a parent                                                         | Parts rail; questions come to Needs you                                                       | T5, N1                 |
| 1.4 Agent's browser, terminal, picked elements                                                  | Preview and Terminal tabs                                                                     | T6                     |
| 1.4 Links in answers                                                                            | Task's Code tab                                                                               | K3                     |
| 1.5 Approvals (all kinds, Always allow, deny and explain, identical requests)                   | Sheet footer and the Needs you list                                                           | N2a, N2b, N3           |
| 1.6 Reviews: states, Keep, Discard, Ask, Undo, summary, explain                                 | Review tab                                                                                    | R1 to R4a              |
| 1.6 Hunks, line comments, last step, risk order, protected files, hooks warning, weakened tests | Review file pane and groups                                                                   | R1, R3, R4b            |
| 1.6 Check, failed check, screenshots, main moved, conflicts, not copied                         | Summary and decision bar                                                                      | R2, R4b                |
| 1.6 Pull request, second opinion, attempts, keep and commit                                     | Review > More                                                                                 | R5                     |
| 1.7 Task board (claims, questions, notes)                                                       | Parts rail; a note to all parts from the parent's composer                                    | T5, T1c                |
| 1.8 History                                                                                     | Earlier tasks; Search or run                                                                  | H6                     |
| 1.9 Audit log                                                                                   | Settings > Access > Activity log (a sheet); per task under More                               | S5, A4                 |
| 1.10 Skills and instructions, Teach the project, tool-server switches                           | Settings > Agents > Skills and tools (a sheet)                                                | S5, G4                 |
| 1.11 Agent browser                                                                              | Preview tab; allowing a site is an approval                                                   | T6, N2b                |
| 1.12 Dev servers                                                                                | Preview tab; definitions in Settings > General > Servers                                      | T6, G3                 |
| 1.13 to 1.15 Tree, viewers, editor, tabs, split, local history                                  | Project Code sheet                                                                            | K1a                    |
| 1.16 Language servers, problems                                                                 | Extras > Code intelligence; count in the Code footer                                          | G2, K1b                |
| 1.17 Search in files                                                                            | Code > Search                                                                                 | K1a                    |
| 1.18 Git                                                                                        | Code > Git; none in a task's Code tab                                                         | K1a, K4, K2            |
| 1.19 Terminal                                                                                   | Drawer in the Code sheet; a task's terminal as a tab                                          | K1b, T6                |
| 1.20 Palette, keyboard                                                                          | "Search or run"; Settings > General > Keyboard shortcuts                                      | S2, P0-6, G3           |
| 1.21 Notifications, done sound, toasts                                                          | Settings > General; one Undo line place                                                       | N5, G3                 |
| 1.22 / 4 Settings panes                                                                         | Five groups                                                                                   | G1 to G4, A3a, A3b     |
| 1.23 / 5.3 Phone                                                                                | Settings > Devices; the phone app                                                             | G4, G6                 |
| 2 States and everything that can need the person                                                | One card shape in Needs you, one count                                                        | H1, N1                 |
| 3 Levels, rules, Always allow, folders, sandbox line                                            | Chip, menu, Settings > Access                                                                 | A1 to A5, AC1 to AC6   |
| 3 Network hosts, keys, trust                                                                    | Settings > Access > More                                                                      | A3b                    |
| 3 Protected paths, direct mode, separate copy, research, plan first                             | Unchanged in the core; copy by default, the others under More                                 | H4b, R4b               |
| 5.1 Several repositories                                                                        | Extras switch; "All of <project>" chip; review list by repository                             | G2, H4b, R1 (L1 later) |
| 5.2 Remote machines                                                                             | Settings > Devices; the machine in the project menu                                           | G4, S2                 |
| 5.4 Schedules                                                                                   | Extras > Schedules; runs are normal cards                                                     | G2, H1                 |
| 5.5 Second opinion, 5.6 Attempts                                                                | Extras; Review > More; attempts are parts of one card                                         | G2, R5, H1             |
| 5.8 Side questions                                                                              | Composer `@` menu: "Ask without interrupting"                                                 | T2                     |
| 5.10 Tool servers                                                                               | Skills and tools                                                                              | S5                     |
| 5.12 Accounts and providers                                                                     | Settings > Agents; pickers under More                                                         | G4, H4b                |
| 5.13 GitHub issues as context                                                                   | Composer `@` menu                                                                             | H4a                    |
| 5.13 Check before review, copy setup (hand-written files)                                       | Unchanged; named in Settings > General > Copies                                               | G3                     |
| 5.13 Git agent actions, Write tests, What's new, Ask agent                                      | Code > Git and editor menus, kept                                                             | K1a                    |
| 5.13 Headless mode                                                                              | Unchanged; browser-safe keys                                                                  | P0-6                   |

---

## 6. Tests

### 6.1 End-to-end (the budget is nearly used up: do not add, replace)

Today: 66 tests in 26 files, 61 s of the 70 s one-worker budget
(`just e2e-budget`). Rules:

- Phases 0 to 2 add **no** e2e test. New behaviour is covered by model tests
  and one mount test per component.
- Phase 3 swaps file by file. A commit that adds a board test deletes the
  old tests of the same flow, and sets the stored UI choice in the test
  helper (`tests/e2e/test.ts`: `loadProject` gains the choice; new helpers
  `openCard`, `openCode`). Target after the swap: at most 62 tests and 60 s.
- The measuring and click-through scripts of the mockup live under
  `tests/e2e/ux/` and are run by hand (`just ux`), outside the budget.

| Step | Old spec (tests)                                                                                              | Fate                                                                                                                                                                                                                                                                                                                                              |
| ---- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E1   | `layout` (2), `inbox` (1)                                                                                     | Die. One new test: the window never scrolls, column 1 does not move when a sheet opens, the sheet's tab and file survive a reload                                                                                                                                                                                                                 |
| E2   | `shell` (5)                                                                                                   | 4 remain, rewritten for the top bar and first run; "a view keeps the tabs in sight" dies                                                                                                                                                                                                                                                          |
| E3   | `agents` (18), first half                                                                                     | Board flows: start from the Coordinator field and see the card; answer an approval with scoped keys, the card settles and tidies; stream, reply, stop; plan first and a queued reply; `@` file and keep awake; items as tasks                                                                                                                     |
| E4   | `agents`, second half                                                                                         | Review flows: keep from the keyboard and Undo; three parts kept, discarded, sent back; draft pull request; protected files; go back to a message; setup fails then starts; research report and a schedule; earlier tasks. "Tasks beside the open task" and "at 1024x700 the answers are in sight" merge into E3's approval test. Target 15 in all |
| E5   | `a11y` (2)                                                                                                    | Same two, on the board with a sheet open and on Settings                                                                                                                                                                                                                                                                                          |
| E6   | `policy` (1), `network` (1), `agent-setup` (1)                                                                | Two tests on Settings > Access (levels and folders; rules, sites and trust)                                                                                                                                                                                                                                                                       |
| E7   | `editor` (3), `tabs` (5), `split` (1), `tree` (3), `search` (1), `git` (4), `lsp` (2)                         | Kept; only the way in changes (`openCode`). `tabs` and `split` follow decision D8                                                                                                                                                                                                                                                                 |
| E8   | `terminal` (3), `servers` (1), `browser` (1), `catalog` (1)                                                   | Kept; entry through the drawer, the Preview tab and the sheets                                                                                                                                                                                                                                                                                    |
| E9   | `palette` (2), `menu-bar` (1), `words` (1), `phone` (1), `phone-app` (2), `machines` (1), `claude-driver` (2) | Kept with new selectors; `words` gets the budgets of the new screens                                                                                                                                                                                                                                                                              |

### 6.2 The board and sheet state machine (`home/columns.svelte.ts`, `needs/queue.ts`, `task/footer.ts`)

Pure tests, no DOM, fake clock:

- A new task appears at the end of Working; nothing else changes order.
- Answering a card (Allow, Deny, an option, Keep, Discard) changes its word
  and second line at once, leaves `shown` as it was, and lowers the column
  count and the top-bar count by one in the same tick.
- `tidy()` runs when the pointer leaves the board, when a sheet closes, when
  the Needs you list closes, when keyboard focus leaves a column, and on
  return from being away; never between two clicks inside a column, and never
  while the pointer is over a card that would move.
- A card that comes to need the person while settled returns to "waits" in
  place (no move at all).
- Counts never exceed limits ("3 of 3 agents" with a queue of 2).
- `next(after)` walks approvals, questions, failed things and reviews once
  each and ends in "Nothing else needs you."; a settled card is skipped.
- The frozen list of the popover keeps rows and heights after an answer.
- Footer: for every state exactly one box; after an answer the box is a
  result line and nothing focusable sits where the decision buttons were.
- Sheet memory: tab, scroll and file survive opening a popover, the
  composer, Settings, another task and back.
- Composer: after Start the field is empty and keeps focus.

Component tests (one each): column 1's boxes are equal before and after a
sheet opens; approval keys do nothing from the title, a tab, the access
menu and the Coordinator field with text in it; a double click on Keep
keeps once.

### 6.3 The access model (core, `crates/core/src/policy/tests.rs`, insta tables)

- Level x sandbox (trusted, none with opt-in, none without) x call kind
  (read tool, read-only command, edit in copy, edit of a file that decides
  what commands run, command, web request, key, push to own branch, push
  elsewhere, Ovra's own files): one snapshot table. No cell is looser than
  ADR 0019 says.
- A task's level differs from the project's and wins; parts take the parent's.
- A level change answers no waiting request unless `run_waiting` names it.
- Full access: the three "Always asks" rows ask; a stricter folder rule
  holds; a phone and a remote machine are refused; running tasks keep their
  level when the project default changes.
- Reads: every refusal of Appendix C.5 and of `unsandboxed-rules.md` has a
  case.
- Always allow: never offered for the excluded kinds; a prefix rule is
  marked as one; `saved_answers` off means no `auto` rule counts without a
  sandbox.
- UI: `access/words.ts` has a test that no sentence shown without a sandbox
  says "never", "nothing" or "only you" about something that rests on
  Ovra's checks.

### 6.4 Accessibility

- axe on the board, a sheet, the Needs you list, the composer, Settings
  (the two e2e tests of E5, plus axe in mount tests with jsdom where cheap).
- Contrast: `shell/theme.test.ts` checks every text token pair used by the
  new areas at 4.5:1, icons 3:1, both themes; `text-3` is never a text colour.
- Focus: into sheets, popovers and Settings and back to where it came from;
  never on `body` after an action; result lines take it; Settings traps Tab;
  covered controls are inert.
- Names and states: icon buttons have labels; switches have real names;
  `aria-current`, `aria-selected`, `aria-expanded`; headings and landmarks
  (one `main` for the board, a `dialog` role for the sheet's title).
- Announcements: changes of the count, settles and Undo lines go through
  `Announcer`.
- Keys match on `KeyboardEvent.code`; no bare letters; every target at
  least 24 px; reduced motion respected.

### 6.5 Mac checklist (I5)

Run on a real Mac in the app window (WebKit): system font metrics and line
heights; blur behind menus; `inert`; focus rings; scroll positions kept;
`Cmd+N`, `Cmd+J`, `Cmd+K`, `Cmd+Enter`, `Cmd+Backspace`, `Cmd+Shift+K`,
`Option+Down`; both themes; 1100x700; the no-sandbox sentences; a full task
from the Coordinator field to Keep and Undo.

### 6.6 Unit-test time

The UI suite uses about 8.5 s of 10 s. `AgentsPanel` and `Inbox` mount tests
are the heavy ones. T1a to T1c and R1 turn them into model tests as they take
the logic out, which frees time before new mount tests are added. If
`just test` goes over its line in phases 1 or 2, the track that broke it
first converts one more old mount test of the area it replaces. No budget
is raised by an agent.

---

## 7. Risks and decisions (answered by the owner, 2026-12-01)

The owner approved every recommendation below on 2026-12-01, the three
security loosenings (D1, D2, D10) included. An approved loosening still
needs the independent reviewer's verdict on its code and on ADR 0019 before
it lands; until AC1 lands, new projects keep "Ask first".

| #   | Decision                                                                                                                                                                                                                                        | Recommendation                                                                                                                                                                                                                 | Owner's answer                                                                                                                                                                  |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | **Default level for new tasks**: Edit files where there is no sandbox (Mac today), Work alone where a trusted sandbox is on. Before, both started at "Ask me first", and `unsandboxed-rules.md` said nothing turns the opt-in on for the person | Yes, for projects opened after the change, with the chip "Suggested on this Mac"; projects that exist keep their setting                                                                                                       | Decided: Edit files on a computer without a sandbox and Work alone where a trusted sandbox is on, for new projects only; existing projects keep their setting, owner 2026-12-01 |
| D2  | **Work alone and Full access without a sandbox** run commands without asking. The decision card of 2026-12-01 said "Everything, commands too", but the landed spec keeps commands asking                                                        | Yes, behind the second press with the risk sentence (AC5, AC6). Never from the phone                                                                                                                                           | Decided: yes, behind a second press with the risk sentence; never from the phone, owner 2026-12-01                                                                              |
| D3  | **Drop the Tasks/Code switch and the Reviews screen**                                                                                                                                                                                           | Yes. `Mod+E` opens the Code sheet; "Reviews" in the palette opens the Needs you list                                                                                                                                           | Decided: yes, `Mod+E` opens the Code sheet and "Reviews" in the palette opens the Needs you list, owner 2026-12-01                                                              |
| D4  | **A board with 1 to 3 tasks is mostly empty**, and D1 of 2026-11-25 rejected a board as home                                                                                                                                                    | Accept. Use the new board on a real project for a few days behind the switch (after I1) before X1; cards keep one size, columns do not stretch                                                                                 | Decided: accept; try it on a real project behind the switch before X1, owner 2026-12-01                                                                                         |
| D5  | **The review beside the board is narrow** (46 to 65 columns of diff)                                                                                                                                                                            | The Review tab opens with the board hidden when the window is under 1440 wide, unless the person chose otherwise for that task; the top-bar count and `Mod+J` stay                                                             | Decided: the Review tab hides the board under 1440 unless the person chose otherwise for that task, owner 2026-12-01                                                            |
| D6  | **A settled card stays under Needs you until you leave**                                                                                                                                                                                        | Ship as in round 3 (grey, labelled, not counted, tidy on leave). If the owner's eye still reads it as waiting, the fallback is a one-line stub in the same slot; it changes one component                                      | Decided: ship as in round 3, with the one-line stub as the fallback, owner 2026-12-01                                                                                           |
| D7  | **Verification on a real Mac** (mockups were checked in Chromium on Linux only)                                                                                                                                                                 | Required before X1; checklist 6.5                                                                                                                                                                                              | Decided: required before X1, checklist 6.5, owner 2026-12-01                                                                                                                    |
| D8  | **Code: one file at a time, or today's tabs**                                                                                                                                                                                                   | Keep today's tabs and split inside the project Code sheet (the code and its tests exist; the concept's own risk 2 goes away). One file at a time only in a task's Code tab. The pin stays as today (shown only on pinned tabs) | Decided: today's tabs and split in the project Code sheet, one file at a time in a task's Code tab, owner 2026-12-01                                                            |
| D9  | **Every task through the Coordinator by default** costs one more agent session per task, and only Claude can coordinate today                                                                                                                   | Follow the concept for Claude; other agents start as one worker in a copy. Add "One agent, no Coordinator" under More and look at the cost after a week                                                                        | Decided: Coordinator by default for Claude, other agents as one worker in a copy, "One agent, no Coordinator" under More; look at the cost after a week, owner 2026-12-01       |
| D10 | **"Saved answers" as its own opt-in** (AC3), apart from the level opt-in                                                                                                                                                                        | Yes; it is what ROUND-3 rule 5 asks for                                                                                                                                                                                        | Decided: yes, its own opt-in, owner 2026-12-01                                                                                                                                  |
| D11 | **Count a part's question in Needs you** (2026-11-25 kept them out of the count)                                                                                                                                                                | Yes, counted, still without sound or toast                                                                                                                                                                                     | Decided: yes, counted, still without sound or toast, owner 2026-12-01                                                                                                           |
| D12 | **A temporary switch between the old and the new UI** (the rules say no flags)                                                                                                                                                                  | Yes, for phases 1 to 3 only; X2 removes it                                                                                                                                                                                     | Decided: yes, for phases 1 to 3 only; X2 removes it, owner 2026-12-01                                                                                                           |
| D13 | **Extensions**: part of this redesign, a later phase, or out (section 10)                                                                                                                                                                       | A later phase with its own spec; only the free slots of section 10 are part of this plan                                                                                                                                       | Decided: a later phase with its own spec; only the free slots are kept now, owner 2026-12-01                                                                                    |

Other risks:

- **`AgentsPanel.svelte` holds the list, the new-task box and the open task
  in 3348 lines.** T1a to T1c take the logic out while the old panel keeps
  using it; this is the slowest path of the plan. Start it first.
- **Two UIs in one build for three phases.** They share stores, so a store
  change must keep both working. The old UI is frozen from phase 3.
- **Full access on a computer with a sandbox** cannot take effect in the
  middle of a turn; the agent's process restarts between turns. The risk box
  must say "from its next step".
- **A task's Code tab cannot list or search the copy yet** (O2). v1 shows
  Changes and opens changed files; the full tree comes later.
- **Levels in "Work in my folder" tasks**: edits and commands there always
  ask today (ADR 0015). The chip for such a task offers Ask first and Full
  access only, and says why.
- **Preview** (dev servers, agent browser) works on Linux only; the tab and
  its Settings rows are hidden elsewhere instead of shown dead.

---

## 8. Findings the implementation must fix, not copy from the mockup

From the concept's NOTES.md ("Remains unsolved", rounds 2 and 3) and the
round-2 reports (both in the shared files).

1. **Parts are unreachable under 1440** (the rail is hidden). Add the header
   button with a popover (T5).
2. **With the board hidden there is no Coordinator field.** `Mod+N` opens
   the composer as an overlay in its usual corner (H4a); the top bar always
   shows the count and, while a sheet is open, "Working 3" beside it, since
   Working and Finished are covered (S2).
3. **A task started while a sheet is open is invisible.** The "Started" line
   stays until dismissed with the whole title (H5); Open goes to the card.
4. **The open composer covers the bottom cards of Needs you.** The column
   gets bottom padding equal to the open composer, so covered cards can be
   scrolled into view; nothing reflows (H4a).
5. **Position is not state until tidy.** Settled cards are skipped by
   `Mod+J` and by the count, announced to screen readers as moved, and the
   keyboard gets a tidy when focus leaves the column, not only when the
   sheet closes (H2).
6. **Always allow.** The mockup's main example honestly offers none; build
   both paths (offered with the first-press opt-in; not offered with the
   reason from the core) and never build a prefix rule in the UI (N2b, AC4).
7. **The sandbox-on half of the access model was never drawn.** Build both
   sentences and both defaults from `access/words.ts`; test on Linux with a
   fake sandbox report (A1).
8. **Security copy.** Use the ROUND-3 sentences exactly (Appendix C has them
   in place): "Ovra never
   force-uploads. A command that names a forced upload always asks."; "No
   agent tool can change these. A command that names these files always
   asks."; "Outside its copy: nothing that it named."; "Sites the agent's
   own fetch may open without asking"; "Agents ask before the first use of
   each key."; "The agent says: ..." before any claim of the agent (A1, N2a).
9. **Things drawn but dead in the mockup** all exist today and must be wired:
   `@` mention, Preview, the task terminal, Details, Rename, Archive, "Go
   back to here", the options under More in the composer, "Upload and open a
   pull request", rows of Earlier tasks, opening a past command's output.
10. **Nothing says what changed while you were away.** One line on the board
    on return, from `away.svelte.ts` (H5).
11. **No resting state.** "Nothing else needs you." where Next was (N4).
12. **Too much warm colour with a sheet open.** Warm only on a card's state
    line, the top-bar count and the sheet's state word (P0-3 rule).
13. **Words.** The field says "What should be done?" (the Coordinator is
    named in its tooltip and in first run); no repository tag on cards of a
    one-repository project; "Tidy" is not a word in the UI; "Upload" with
    "push" in the tooltip.
14. **First run.** No "You pay them as you do now"; install lines come from
    the core and can be copied; the card does not jump when help opens (G5).
15. **Pixels left open.** Inner radius = outer minus inset inside the sheet
    (composer, decision bar); line-number buttons at least 24 px; one left
    edge per Settings column; selected options do not change width; every
    cut text has a tooltip; control heights only 28, 34, 38.
16. **Keys in a browser tab.** `Mod+N`, `Mod+J` and `Mod+K` belong to the
    browser in headless mode; give them stand-ins as today's shortcuts have
    (P0-6).
17. **The map's wrong rows.** Dev servers and skills are per project: say
    "this project" on their Settings rows. GitHub issue tasks and git in the
    editor were missing from the map; they are in section 5 here.
18. **Undo after Keep is far from the eye** (header) and upload is under
    More. The result line names both places (R4a).

---

## 9. What the code says that the concept does not

Found while reading `origin/main`; each is handled above.

- "Board" already means the task board of ADR 0012 in code and protocol.
- Folder rules for folders outside the project landed today; what is still
  missing is rows for the project's own repositories, the fixed last row,
  and write access to such a folder inside a sandbox.
- One switch (`Policy.unsandboxed`) gates rules, Always allow and quiet
  reads together, is off by default, and "nothing turns it on for them";
  the concept's default "Edit files on this Mac" and its separate "Saved
  answers" switch need AC3 and D1.
- Without a sandbox, "Work on its own" equals "Ask before commands" by
  spec, and full access is ruled out by the same spec.
- Access is per project. No task has its own level; a sandboxed process
  cannot leave its sandbox while it runs.
- A project is one folder. Several repositories are links to other projects,
  opt-in, at most three, for a solo worker only; a Coordinator takes none,
  and each repository has its own review item.
- Today's default way to start is "In this folder", not a copy; only Claude
  can be a Coordinator; edits and commands in the person's folder ask at
  every level.
- Nothing carries "waiting since", the "doing now" line or a plan; the UI
  derives the live line from the transcript.
- There are no read marks; `inbox/reading.svelte.ts` is the Explain runner.
- The count today is approvals + reviews + site requests; questions, plans
  and failed tasks are deliberately outside it.
- The phone shares the status words and sections, so P0-2 reaches it.
- `fs` and `search` work inside the project root only.
- Both test budgets are nearly full (e2e 61 of 70 s, UI about 8.5 of 10 s).

---

## 10. Extensions: slots to keep free (a later phase, nothing is built now)

The owner decided on 2026-12-01 (D13) that extensions are a later phase with
its own spec. Do not build any of it. Keep these places free while building
the shell, so that adding them later needs no re-cut:

| Level | What                                                                    | Slot in the Calm board                                                                                                                                                            | Kept free by                                                                                                                                                                               |
| ----- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1     | Agent side: MCP servers, skills, hooks                                  | Settings > Agents (exists: "Skills and tools")                                                                                                                                    | G track; no new UI                                                                                                                                                                         |
| 2     | Languages: LSP, plus formatter and linter as commands, later a debugger | Code sheet only; commands in "Search or run"                                                                                                                                      | K track: keep the language list data-driven; palette entries come from a registry, not a hard-coded list                                                                                   |
| 3     | Inserts into standard places, drawn by Ovra                             | one line or chip on a card; a section in the sheet's task details; palette commands; a pane in Settings > Extras                                                                  | H, T, G tracks: cards, the details rail and Settings panes render from ordered lists of sections, so a list can take one more entry                                                        |
| 4     | An extension's own screen in an isolated webview                        | a sheet over the board, opened only on demand, pinned only by the person; or bound to a file type (`.ipynb`, `.excalidraw`, `.csv`) and opened as an editor tab in the Code sheet | S track: the sheet host takes a "kind" (task, project code, earlier tasks, small views) from a registry; K track: the editor picks a viewer by file type through the existing viewer table |
| -     | Background extensions with no UI                                        | none                                                                                                                                                                              | -                                                                                                                                                                                          |

Rules that follow from the owner's principles and hold whatever is decided:
an extension never adds a place of its own (the three places stay three),
never adds a top-bar item or a board column, never shows a badge or count
outside "Needs you", and anything it wants from the person goes through the
one "needs you" list. Level 3 has no CSS of its own. Levels 3 and 4 are
security code (permissions, isolation, CSP) and need their own spec, an ADR
and the independent reviewer before any work starts.

Decision D13 (owner, 2026-12-01): a later phase with its own spec. Only the
free slots above are part of this plan (they cost nothing: the registries
are needed anyway).

---

## Appendix A. Round 2: rules that bind the implementation

From `ROUND-2.md` in the shared files, written after six critics used the
three mockups (newcomer, ADHD, senior developer, observer and security,
accessibility, pixels and real data). The parts that only told the mockup
authors how to re-measure are left out.

1. **Access model**: exactly Appendix C.
   Levels per task with a per-project default for new tasks: Ask first / Edit
   files / Work alone, and Full access drawn apart below a divider. Two
   presses with the risk sentence for Full access (per task and in Settings
   alike). "Always asks" list of three things survives full access. Stricter
   folder rules survive it. Folder list with the fixed last row "Everything
   else on this computer". The honest one-line sandbox statement that never
   disappears (no "OK, I've read this" that removes it; it is grey, not a
   warning). "Always allow exactly this command in <repo>" with an Undo line;
   prefix rule only in its menu. Reads inside your folders never ask; keys and
   passwords always do. Changing the level never silently answers a waiting
   question. Defaults: Work alone where a sandbox is on, Edit files on a Mac
   ("Suggested on this Mac"). One chip in the same place always; visible also
   where no task is open (project default) and a full-access task is marked
   on the board. "Stop all" exists. A per-task "What it did without
   asking" view exists.
2. **No bare-letter keys.** Allow once = Cmd/Ctrl+Enter, Deny = Cmd/Ctrl+
   Backspace, and only while the approval is the focused thing. Next waiting
   thing = Cmd/Ctrl+J. Review: J/K are NOT used; next/previous file =
   Alt+Down/Up, Keep = Cmd/Ctrl+Shift+K. Show the hints small.
3. **Nothing moves under the pointer, nothing answers itself.** After Allow,
   the card shows "Allowed · Undo is not possible for a command that ran" (or
   plain "Allowed") in the same box at the same height, and the next waiting
   thing is offered by an explicit "Next · 2 left" button in a different
   place from where Allow was. Lists and boards do not re-order while the
   window is in use: order changes only on an explicit action or on return
   from being away, never between two clicks. Starting a new task never
   replaces what you are reading: a line "Started 'X' · Open" appears and the
   card appears; you stay.
4. **One honest count.** "Needs you" counts approvals, questions, results
   waiting for review and failed things, everywhere the same. Each waiting
   thing shows "waiting 12 min". Working tasks show elapsed time.
5. **Review**: summary first (Done / Checked / Left), file list always visible
   beside the diff with the FILE NAME first (truncate the folder in the
   middle), a "viewed" tick per file and "4 of 30 read", generated files
   folded, a line comment that becomes part of "Ask for changes" (drawn, not
   hover-only), multi-line "Ask for changes" field, Checked as the real
   commands with results. Failed check: primary button is "Ask the agent to
   fix it", "Keep anyway" is a quiet button; one "ask" button only. Plain
   words for what Keep does: "Keep adds these changes to your project
   (branch main). Nothing is uploaded." and after Keep an Undo line plus one
   quiet "Upload and open a pull request" where the project has a remote.
   An approval that arrives while you review can be answered from the
   "Needs you" control without leaving the review (a popover holding the
   same card); your open file and scroll position are kept when you come back
   to any task.
6. **First run**: mentions that the agent needs the user's own account and
   that Ovra does not bill; no row that reads as an error before the user did
   anything; no dead buttons on the path; ends in the first task.
7. **Finding an old task**: "Earlier" opens a real list with search.
8. **Accessibility**: no text under 4.5:1 (`text-3` only for decoration;
   placeholders and shortcut hints use `text-2`); diff +/- signs at least
   4.5:1; visible focus on every control including folded rows and the main
   input; `aria-live="polite"` region for "needs you" changes and Undo lines;
   focus moves into popovers and sheets, is trapped in modal ones, returns on
   close; Escape closes the innermost thing only; headings and landmarks;
   `aria-label` on icon buttons and real names on switches;
   `aria-current`/`aria-selected`/`aria-expanded` state; tooltips (title) on
   every truncated text; the waiting-thing control comes early in Tab order.
   Icon-only buttons in the chrome get a text label where there is room.
9. **Small windows and harsh data**: designed widths 1440, 1280 and 1100x700
   (below that a minimum window size is fine: say so). Long project and
   repository names, 90-character titles, 400-character commands, long paths,
   wide code blocks and Markdown tables (give tables a style; wide blocks
   scroll inside themselves, never the page), 25 tasks, an 80-file review in
   3 repositories: nothing overflows, overlaps or pushes a button out.
10. **Words**: no "main", "pushed", "worktree", "sandbox" without its plain
    explanation the first time; the level names above; status words from one
    list: Working, Asks you, Wants approval, Ready for review, Check failed,
    Setup failed, Kept, Discarded, No changes, Stopped, Queued. "Done" is not
    a status. (No changes added 2026-12-02: a task that finished without
    changes read as Stopped, which looked like a failure. Setup failed added
    the same day: a part whose copy could not be set up read as Stopped and
    was folded away, though it waits for Retry or Start anyway.)

## Appendix B. Round 3: rules that bind the implementation

From `ROUND-3.md` in the shared files, written after the round-2 critiques.

1. **Double click is safe.** Whatever replaces a decision button (Keep, Allow,
   Deny, Discard, Start) must not be a control in the same spot: the result
   line sits where the buttons were as plain text for at least 600 ms or the
   follow-up controls (Undo, Next, Open, pull request) sit elsewhere. Undo is
   never under where Keep was. After any decision, keyboard focus goes to the
   result line (tabindex -1), never to a destructive or navigating control;
   Cmd/Ctrl+J focuses the card itself, never Discard.
2. **Approval keys are scoped**: Cmd/Ctrl+Enter and Cmd/Ctrl+Backspace act only
   while focus is inside that approval card and not in a text field.
3. **Places are kept**: opening and closing the Needs-you popover, the new-task
   box, Settings or the sheet never resets a scroll position (transcript,
   file list, diff) or the open file. "Ask the agent to fix it" / "Ask for
   changes" + Send leaves you where you are with a result line.
4. **Nothing moves by itself**: no line that times out and shifts rows. A
   "Started 'X' · Open" line stays until dismissed or overlays without
   shifting. Focus after Start stays in the task field (empty), not on Open.
5. **Security copy** (the replacement sentences are in place in Appendix C):
   never state the agent's claim as Ovra's fact ("The agent says: ...");
   nothing says "never", "nothing", "only you" where it rests on Ovra's
   checks without a sandbox. "Always allow" where there is no sandbox is an
   explicit opt-in: the first press shows, inline in the card at reserved
   height, one risk sentence and "Turn on saved answers on this Mac and
   allow"; later presses are one press with an Undo line visible at once.
   Not offered for installers, migrations, interpreters, network tools,
   deletes or git writes; where it is absent the card says "Always allow is
   not offered for commands that install or change data." Prefix rules are
   labelled as prefix rules everywhere. "Give full access for every new
   task" does not change running tasks. The top-bar "N tasks with full
   access" is a button listing them with Turn off and Stop all.
6. **Tab order and hidden things**: covered or hidden controls are inert; the
   waiting card is reachable in at most 3 Tab stops from the top (skip link
   or early order); focus never falls to body after an action.
7. The remaining pixel items of the round-2 pixel report are in section 8,
   item 15: overlaps with long names, cut sentences, moving buttons, the
   last contrast misses.

## Appendix C. The access model

Section 5 of the observer and security critic's round-1 report
(`critique/round-1-observer-safety.md` in the shared files), which ROUND-2
rule 1 makes binding. The wording fixes of ROUND-3 rule 5 are applied; the
replacement sentences come from the same critic's round-2 report
(`critique/round-2-safety-a11y.md`, shared finding 2 and B's findings 2 and
3). Where a sentence was replaced, the list at the end says which. The
owner's decisions D1, D2 and D10 are written in. ADR 0019 is the decision
record; if the two differ, the ADR wins. "spark", "spark-api" and
"spark-docs" are the mockup's example project and repositories.

### C.1 Two ideas that the UI must keep apart

- **What Ovra holds for sure** on any OS, because Ovra does it itself, outside
  the agent: keeping a result into the project, Ovra's own upload, using a
  stored key, loading the project's own agent settings, changing access
  through Ovra. These can be promised.
- **What Ovra can only check**: the tool call the agent names. Inside a
  sandbox the check is backed by the OS. Without one it stops mistakes, not a
  tricked command. The UI says which of the two applies on this computer, in
  one line that never disappears (grey, under the levels):
  - sandbox on: "Agents here run in a sandbox: outside their folders and
    allowed sites nothing is reachable."
  - no sandbox: "This Mac has no sandbox yet. Ovra checks what the agent
    names, but cannot contain what a command does once it runs."
- On a computer without a sandbox, every list that rests on such checks (the
  "Always asks" list, the folder list, the site list, "Never asks about")
  carries the line "On this Mac these are checks on what the agent names."

### C.2 Levels

Per task, with a default per project for new tasks. Three steps of one ladder,
and full access drawn apart from them (below a divider), because it is a
different kind of thing.

| Level           | Line under the name                                                                                                                    | Asks about                                                                                                                                              |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ask first**   | "Reads freely. Asks before every change."                                                                                              | every edit and every command that is not a plain read                                                                                                   |
| **Edit files**  | "Edits files in its own copy. Asks before commands."                                                                                   | commands (with "Always allow exactly this command"); edits outside the copy; files that decide what commands run (`package.json`, `Makefile`, CI files) |
| **Work alone**  | sandbox on: "Edits and runs commands in its own copy." No sandbox: "Edits and runs commands. Nothing keeps a command inside its copy." | anything it names outside its folders; a site not on the list; a key; a push beyond its own branch                                                      |
| **Full access** | "Asks only about 3 things. Works as you, on the whole computer."                                                                       | only the "Always asks" list below                                                                                                                       |

- **Exact default** (owner, 2026-12-01, D1; for projects opened after the
  change, existing projects keep their setting). Where a verified sandbox is
  on (Linux today): **Work alone**, in a separate copy. Where there is none
  (Mac today): **Edit files**, shown with the chip "Suggested on this Mac".
  Edit files is safe to default without a sandbox because file-tool edits
  are plain data whose path Ovra can check (resolved for links, inside the
  copy, not a protected file); commands are not.
- **Work alone without a sandbox** is offered, not hidden (owner,
  2026-12-01, D2), and picking it shows a sentence and a second press: "On
  this Mac nothing contains a command once it runs. A wrong or tricked
  command can reach beyond these folders."
- **Full access** means the same on every OS: the agent runs outside the
  sandbox, as the person. Sentence (one, shown on choosing, with "Give full
  access"): "The agent can change or delete anything your account can and use
  the network, without asking. Discard cannot undo what it changes outside its
  copy." With no sandbox the last words of C.1's line already say the rest;
  with a sandbox add "This task leaves the sandbox." (It does so from the
  agent's next step: the process restarts between turns.)
- **How many presses.** One task: chip in the task header, "Full access",
  "Give full access" (three). Also from an approval: "Change access...". For
  good: Settings > Access > "New tasks start with" > Full access > the same
  box, with "for every new task in spark. Tasks that are already running
  keep their level." (three after opening Settings). Per project only, never
  for all projects at once, never from the phone, never on a remote machine.
- **Changing the level never answers a waiting question silently**: the
  confirm button says "...and run the 1 waiting command" or the card stays.

### C.3 "Always asks", even at full access

Short, in plain words, shown in Settings > Access and linked from the
full-access box ("3 things still ask"). They cost the observer almost
nothing, because a normal task never meets them:

1. **Keys and passwords**: files like `.env`, `*.pem`, `~/.ssh`, `~/.aws`,
   the keychain, and the first use of a key the person gave Ovra in a task.
   Settings says of stored keys: "Agents ask before the first use of each
   key."
2. **Uploading (pushing) anywhere but the task's own branch.** "Ovra never
   force-uploads. A command that names a forced upload always asks."
   (Uploading its own branch and opening a pull request can be set to not
   ask.)
3. **Ovra's own rules and the agent's own settings**: the access settings,
   the activity log, `.ovra/`, the agent's settings and hooks. "No agent
   tool can change these. A command that names these files always asks."

Also held without being a question, at every level: files that can run code
or change agent rules are left out of Keep unless the person ticks them in the
review; the project's own agent settings load only after "Look and decide".

Honesty: rows 1 and 3, and the forced upload of row 2, are checks on what
the agent names. On a computer without a sandbox the list carries the line
from C.1; it must not say "never" about them.

### C.4 Folder rules

- One list: each repository of the project, extra folders outside it, and a
  last fixed row **"Everything else on this computer · Asks first"** (at full
  access: "Open while a task has full access").
- Three choices per folder, visible at once: Read only / Read, ask before
  writing / Read and write. "Add a folder..." for one outside the project, and
  the same from an approval ("Let agents write in ~/Documents/spark-specs").
- **A rule the person made stricter stays at full access**; the full-access
  box lists them ("2 folder rules stay: spark-docs, spark-specs · Lift"). The
  implicit last row is what full access opens.
- In a sandbox a folder rule is real (it becomes the sandbox's read and write
  lists; an extra folder there is security code and needs its own review).
  Without one it holds for named files only, and the line from C.1 says so.
- Rules, levels and saved answers are kept in Ovra's own data, shown with
  "No agent tool can change these. A command that names these files always
  asks." The project's own agent settings that allow things are counted and
  shown in the same pane.
- The site list is headed "Sites the agent's own fetch may open without
  asking": without a sandbox it binds the agent's fetch tool, not a command.

### C.5 Reads that never ask (the rule behind the promise)

UI sentence: "Reading inside your folders never asks. Keys and passwords
always do."

A call counts as a read only when all of this holds; otherwise it is an
ordinary command at the task's level:

- It is the agent's own read, search or list tool, **or** a command made only
  of programs from a fixed list (`cat`, `head`, `tail`, `ls`, `wc`, `stat`,
  `file`, `grep`, `rg`, `diff`, `tree`, `du`, `pwd`, `which`, `sed -n` with
  print-only scripts, git's reading subcommands as ADR 0015 lists them).
- Programs are matched by parsing, not by prefix, with a refusal list of flags
  that write or run: `sed` scripts containing `w`, `e` or `r`; `-i`;
  `find` at all (it has `-exec`, `-delete`); `rg --pre`; `sort -o`;
  `git --output`, `-c`, `--ext-diff`, `--textconv`, `--open-files-in-pager`;
  `tail -f`. Nothing that can reach the network (`curl`, `wget`, `nc`,
  `ssh`) and nothing that takes code (`awk`, `xargs`, `env`, shells,
  interpreters) is ever on the list.
- Pipes between listed programs are fine (`grep ... | head`), which removes
  most of today's noise. Any other shell syntax makes it a command: `;`, `&`,
  `>`, `<`, backticks, `$(`, `$VAR`, a leading `~user`, a newline.
- Every path, after resolving links, is inside a folder the task may read, is
  not a key or password file, and is not the agent's own state folder.
  No path means the task's folder.
- git reads never ask only when the repository's git settings name no program
  inside the project (file monitor, text conversion, external diff, pager);
  otherwise they ask once and say why.
- Reads are still written to the activity log.

This is security code: the list, the parser and the path check need the
independent reviewer and attack tests (the cases in this section are the
first test list). The parser that landed on 2026-12-01
(`crates/core/src/policy/reads.rs`, `docs/specs/unsandboxed-rules.md` item 3)
differs from this list in places (it takes `find` with looking tests only,
and parts joined by `;`, `&&` and `||`); ADR 0019 says how the two meet.

### C.6 Always allow

- Button text: "Always allow exactly this command in spark-api". One press
  allows and saves; an Undo line follows at once ("...may now run ... without
  asking · Undo") and the rule appears under "Never asks about" with its
  date.
- "Any command that starts with `cargo test`" is a second choice in the
  button's menu, with: "Runs whatever this project's scripts say." A prefix
  rule is named a prefix rule everywhere: in the menu, in the result line
  ("anything that starts with ...") and in the Settings list.
- Not offered, in either form, for installers, migrations and other commands
  that change data, interpreters, network tools, git writes, deletes,
  commands with a URL or password, or anything on "Always asks". The card
  then says: "Always allow is not offered for commands that install or
  change data."
- Without a sandbox it is an explicit opt-in of its own, "Saved answers on
  this computer" (owner, 2026-12-01, D10). Until it is on, the first press
  shows, inline in the card at reserved height, the risk sentence "Nothing
  contains it on this Mac." and the button "Turn on saved answers on this
  Mac and allow"; later presses are one press with the Undo line. Never on
  the phone.

### C.7 The indicator and watching

- One chip, same place always: in the task header the task's level; in the
  top bar the default for new tasks ("New tasks: Edit files"), or, when
  something is loosened, calm text with a glyph, not a badge: "1 task with
  full access" or "New tasks: full access". It is a button whose list names
  those tasks, has "Turn off" for each and **"Stop all agents"**. Cards of
  full-access tasks carry the open-lock glyph.
- While watching: the steps with the current one, the live line with a
  timer, Stop always in the header, Stop on the phone, "Go back to here"
  drawn in the transcript.
- After watching: the result summary of a full-access task has the line
  "Outside its copy: nothing that it named." or the list of what it named
  there, which Discard cannot undo. A per-task "What it did without asking"
  view is under More.
- Before any claim that comes from the agent (why it wants a command, what
  it did): "The agent says: ...".
- Optional tick for the observer, later (L6): "Don't stop for questions:
  choose the safest option and list the assumptions."

### C.8 Sentences replaced after round 2

| Was (round 1 or the mockups)                                            | Is                                                                              |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| "a forced push is never possible" / "A forced upload is never possible" | "Ovra never force-uploads. A command that names a forced upload always asks."   |
| "Only you change these. No agent and no file in the project can."       | "No agent tool can change these. A command that names these files always asks." |
| "Outside its copy: nothing" / "0 outside its copy" / "nothing changed"  | "Outside its copy: nothing that it named."                                      |
| "Sites agents can reach" / "Agents may fetch from these"                | "Sites the agent's own fetch may open without asking."                          |
| "Keys: agents use them without seeing them."                            | "Agents ask before the first use of each key."                                  |
| Work alone, no sandbox: "Edits and runs commands in its own copy."      | "Edits and runs commands. Nothing keeps a command inside its copy."             |
| Full access: "Never asks. Works as you, on the whole computer."         | "Asks only about 3 things. Works as you, on the whole computer."                |
| An agent's reason shown as a fact                                       | "The agent says: ..."                                                           |
| "Always allow" without a sandbox: one press, risk in a tooltip          | The first-press opt-in of C.6                                                   |
