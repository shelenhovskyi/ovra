# Setting up the Coordinator: who does what, agent templates, pace

Status: the owner picked variant A of the research page on 2026-12-06
(research page `/mnt/project-files/ovra/coordinator-setup/`).
The other questions on that page took their recommendations. ADR 0033.
Builds on ADR 0011 (providers), ADR 0027 (parts ask the lead), ADR 0028
(Decides), `more-agents.md`, `second-opinion.md`, `model-effort.md` and
`agent-resources.md`.

## Goal

The person sets up how the project's Coordinator works in one place and
changes it later in a few presses or in words: how much it decides alone,
how much it spends, how much of the computer it uses, and which agents do
which kind of work. A typical setup: "Claude plans, Codex writes the code,
Gemini checks it before Keep". Until the person sets anything up, nothing
changes: Claude plans and does every part, as today.

## 1. Where it lives

- The Coordinator page's More menu starts with **Set up the Coordinator…**.
  It opens a page in place of the conversation (`‹ Coordinator` and Esc go
  back). The palette finds it as "Set up the Coordinator".
- The header loses the three Decides buttons. It shows one quiet word
  (Asks me, On its own) only when Decides is not Balanced; the
  word opens the page.
- "Access for new tasks…" moves from More onto the page.
- The page, top to bottom (friendlier variant A, owner 2026-12-08):
  islands of rows in plain words, as in Settings. **Plan** (Keep a plan;
  Plan it together / Open), **Working with you** (How much it decides
  alone: Asks me / Balanced / On its own; Access for new tasks; Tell me =
  Reports; Quiet hours), **Speed and your plan** (Speed = Pace in a menu:
  Lightest, Saver, Standard, Fast, Fastest; Agents at once = Computer:
  2, 3, 6, Your own number…), **Team** (Plans the work, Does the work,
  agents in the cloud, Your agents) and one folded row **More** that
  names what it holds, or what differs from the default ("Leaves 20% of
  plan · Checks in after 2 h"). New agent asks What will it do? (four
  cards), Which agent, Use it for and Name; the rest is folded.
- Settings > Agents keeps what is about the whole app (Claude's program and
  accounts, other agents' cards, Keep changes, Archive). "Agents at once"
  leaves it for the page's Agents at once row.

## 2. Agent templates

A template says who does one kind of work and how.

| Field         | Values                                                                                                                          |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| name          | `^[a-z0-9][a-z0-9-]{0,39}$`, the file's name                                                                                    |
| agent         | `claude`, `gemini`, `codex` (`AgentKind`); the page offers ready providers only                                                 |
| model, effort | Claude only, as `spawn_agent` takes them; others use their own setting ("Its own setting")                                      |
| does          | `plans` (the task's lead), `builds` (a part), `checks` (reads a part's work before Keep), `researches` (a part that only reads) |
| access        | `same` (the task's level, the default) or a lower level; never above the task's                                                 |
| when          | one sentence, at most 200 characters: when the lead picks it                                                                    |
| instructions  | Markdown, at most 20 000 characters, given to the agent after its role                                                          |
| skills        | names from the project's catalog; listed in the instructions as skills to use                                                   |
| fallback      | another template's name, or `claude`; used when the agent is not ready                                                          |

Places:

- **Project**: `.ovra/agents/<name>.md` in the repository, frontmatter plus
  instructions as the body, so a team can commit and share them. `.ovra/`
  is already protected (`protected.rs`): agents do not write it, and a
  Keep that touches it waits for the person. Project templates load only
  in a trusted project; the trust fingerprint covers `.ovra/agents/`, so a
  template changed by a pull waits until the person trusts the project's
  settings again. A template the person saves or removes on the page
  keeps the trust it had.
- **Personal**: kept by Ovra with the person's settings
  (`AgentSettings.templates`), for every project.
- A project template wins over a personal one of the same name. The page
  shows the place in the template's sheet ("This project" / "All my
  projects").
- "Use from .claude/agents" makes Claude templates (`does: builds`) from
  the project's Claude subagents, with their description as `when` and their
  body as instructions. The subagent files stay as they are.

The frontmatter is read by the catalog's parser (`catalog/frontmatter.rs`).
A file that cannot be read shows on the page with its problem and is not
used.

## 3. Who does what

Three steps, per project, kept with the person's settings
(`AgentSettings.team`, by project):

- **Plans and splits**: the lead's template (`does: plans`). Claude only
  for now (the lead needs Ovra's tools and the read-only coordinator role;
  ADR 0011 refuses a coordinator on a provider without them). Its model,
  effort and instructions apply to the lead.
- **Does the parts**: a default template (`builds`) and up
  to 8 exceptions, each a short "when" (for example "UI work") and a
  template. Unset, parts run on Claude as today.
- **Checks before Keep**: Off (default) or a template with `does: checks`.

The lead's role text gets the project's team as data: each template's
name, agent, does and when, and the steps. `spawn_agent` gains an optional
`template` (a name). The lead passes the exception's template when an
exception fits and the default one otherwise; a call without `template`
gets the default step's template from the core, so the person's rule holds
even when the lead forgets it.

How a part starts from a template:

- The provider comes from the template. Its readiness is checked as for a
  solo task; a provider that is not ready (not installed, signed out, out
  of plan) uses the template's fallback, and the part's row says so once
  ("Builder ran on Claude: Codex is not signed in").
- Claude's model and effort come from the template as the level the lead
  asked for, held under the task's cap (`part_level`); the lead's own
  `model`/`effort` on the call win over the template's.
- The access level is the lower of the template's and the task's, also
  after the person changes the task's level (`Worker.access_cap`). A
  `plans` template has no access of its own: the lead runs at the task's.
- The template's instructions and skills go into the part's first prompt
  after the lead's task text, in `<template>` marks.
- `researches` templates start no parts yet: a read-only part needs its
  own kind of session (ADR 0013), a later step. Until then a lead naming
  one is refused, and the lead's list shows only `builds` templates.
- The person's text (when, exceptions, instructions) goes in with every
  `<` escaped, so it cannot close or pose as Ovra's marks.
- The part's row shows the agent only when it is not Claude ("Codex").

The check before Keep: when a task's part asks for review and the step
is set, Ovra runs the checker on it as a second opinion
(`second-opinion.md`, read-only, no web, the part's worktree, a research
place; a checker whose agent is not ready runs on Claude, and the board
says so). Keep, also auto-keep, waits until the check finished on these
very files: a part that changes them is checked anew, a check that waits
for a research place starts when one frees, and after a restart the next
look starts it again. "No problems found" lets auto-keep go on; any other
answer, or a check that could not run (its template gone, research agents
off), goes to the task's lead as an Ovra message (the answer as untrusted
data) and holds the item for the person ("the check before Keep did not
pass"). A check starts only once the part's turn ended, and its answer
counts only when the files did not change while it read them. The
person's Keep waits only while a check runs, not while one waits for a
place.

Billing: the template's sheet says once which plan a non-Claude agent
uses ("Codex uses your ChatGPT plan").

## 4. Pace: Lite, Economy, Standard, Max, Ultra

Per project, kept with the person's settings (`AgentSettings.pace`).
Standard is the default. The three middle levels run on Opus, Lite on
Sonnet below them and Ultra on Fable above them (owner, 2026-12-07).

|                          | Lite                                                             | Economy                              | Standard                   | Max                           | Ultra                          |
| ------------------------ | ---------------------------------------------------------------- | ------------------------------------ | -------------------------- | ----------------------------- | ------------------------------ |
| Parts at once, per task  | 1                                                                | at most 2                            | up to Computer's limit     | up to Computer's limit        | up to Computer's limit         |
| Lead, when no one set it | Sonnet, medium                                                   | Opus, medium                         | Opus, the account's effort | Opus, high                    | Fable, high                    |
| Parts' model             | capped at Sonnet, medium                                         | capped at Opus, medium               | as the lead asks           | at least Opus and high effort | at least Fable and high effort |
| Claude's own subagents   | Haiku (`CLAUDE_CODE_SUBAGENT_MODEL`)                             | Haiku                                | Claude's default           | Claude's default              | Claude's default               |
| Advisor (`--advisor`)    | none                                                             | none                                 | Opus for parts below Opus  | none                          | none                           |
| Context                  | `compact_early` unless the lead asks                             | `compact_early` unless the lead asks | as now                     | as now                        | as now                         |
| Check before Keep        | skipped                                                          | skipped                              | as set                     | default checker (Opus, high)  | default checker (Fable, high)  |
| Tests                    | only the ones the change touches; the full suite once at the end | the same                             | as the lead says           | the full suite in every part  | the full suite in every part   |
| The lead is told         | one part where it can                                            | split little, prefer one part        | nothing                    | split into parallel parts     | as Max, on Fable               |

Fable: `claude --model fable`, CLI 2.1.337. Some plans run Fable only with
usage credits. A Fable session whose turn fails with words that say the
plan has no Fable (`agents/no_fable.rs`) moves to Opus at the same effort
and context, with a note, and tries the turn again at once; from then until
Ovra starts again the project's Ultra reads as Max, so new tasks start on
Opus. Where the person turned usage credits on, Fable runs on them.
Outside Ultra a task runs on Fable only when the person asks: Fable picked
by Start, or asked for in words, which the Coordinator passes on as
`START_TASK fable`; the whole task, parts included, then runs on it. The
Coordinator never chooses Fable itself (owner, 2026-12-08).

Every Claude session of a task also gets `--fallback-model` one step down
(Fable to Opus, Opus or the account's default to Sonnet, Sonnet to Haiku) for an
overloaded model; a usage limit is shared by all models, so it does not
help there. A level the person, Settings or a template chose stays as
chosen. A long run (`run_long`) that passed gives its agent only the
end of its output (1,500 bytes) outside Max and Ultra. Research from 2026-12-06 behind these rows (prices, what each saves):
`/mnt/project-files/ovra/pace-levers/index.html`.

The levels, helpers and caps are enforced in the core
(`orchestration/pace.rs` with `part_level`, the task's working parts in
`slots`, the launch flags in `agent-runtime`); the rest is role text. The page says
under Max once: "Uses your plan about 3× faster". No numbers of tokens or
money (owner, 2026-11-25).

## 5. Computer: Light, Balanced, Most of it

One setting for the computer, not per project (`AgentSettings.computer`).

|                      | Light            | Balanced (default) | Most of it       |
| -------------------- | ---------------- | ------------------ | ---------------- |
| Agents at once       | 2                | fits, 3 to 8       | fits, 6 to 8     |
| Waits below free RAM | 25 % (ends 30 %) | 10 % (ends 15 %)   | 7 % (ends 10 %)  |
| Waits at CPU (30 s)  | 60 % (ends 45 %) | 90 % (ends 75 %)   | 95 % (ends 85 %) |

"Fits" (owner, 2026-12-08: three was too few): Balanced gives each agent
two cores and 4 GiB, Most of it one core and 2 GiB, whichever runs out
first, read once from the computer (`ResourceMonitor::machine`); a
computer whose size Ovra cannot read gets the lower number. Past a task's
places a part is not refused but waits queued and starts when a place and
the memory and CPU below allow; only Lite and Economy refuse a part past
theirs. The lead starts every part its plan can run in parallel, runs parts
that share one simulator, device or full build one after another, and asks
the person for more at once with `request_settings_change` (`agent_limit`)
when that would help.

The 1 GiB floor of `agent-resources.md` stays. A person who set another
"Agents at once" number sees **Custom** with the number; More settings has
the number field. The thresholds become a parameter of `resources::judge`.
Picking a level clears the person's own number, so the level applies.

## 6. More settings (later steps, each its own commit)

- **Leave for me**: Off, 10 %, 20 %, 30 % of the plan's five-hour window. No
  new part starts while the latest known use is above the rest; running
  ones go on. Uses `agents.plan_usage` from running Claude sessions.
- **When Claude hits its limit**: Wait (today) or Switch to a template:
  new parts of waiting tasks start on it.
- **Check in after**: Off, 1 h, 2 h, 4 h. A task running longer gets one
  Coordinator line (a clock, the task's name, "2 h") with Stop; the
  task does not stop by itself.
- **Done means** (lines the lead must meet, given in its role text and to
  the checker) and **After Keep**: Nothing, Commit, Commit and push, Open a
  pull request (through the existing push and PR flows and their asks).
- **Reports**: each step, when a task ends (default), once a day. **Quiet
  hours**: questions wait and are gathered; the phone gets only
  must-answer ones.
- **What it remembers**: the Coordinator's journal (ADR 0028), each line
  with Forget.

Built so far (`team.set_more {project, more}`, `Setup.more`, kept per
project with the person's settings; the default is not kept):

- Leave for me: the lead's `spawn_agent` is refused while a running
  Claude session says the five-hour window is used past the rest; a use
  Ovra cannot learn lets the part start.
- Check in after: the hours are read when the Coordinator starts the
  task; the line is `Said::CheckIn` with Stop while the task works.
- Done means: up to 8 lines of 200 characters, in a task's first message
  (`<done-means>`, lead or one agent) and in the checker's prompt.
- After Keep: Nothing, Commit (a Keep without a message commits with
  the summary's `Done:` line; such a Keep cannot be undone), Push or Pull
  request. Push and Pull request also commit, then send a full Keep of
  a part in a copy of its own to the task's own branch on `origin`
  (`ovra/<task>/<part>`), never another, through the pull request
  flow's pick and push (`publish::after_keep`): built on the branch the
  checkout tracks, protected files only when the Keep took them in.
  Pull request then opens one with the drafted title and body, as
  Create pull request would. A partly kept item or a direct session's
  is not sent. The outcome, or why it failed, is a line on the task's
  board; a failure leaves the Keep as it is, and the part's copy too,
  so the person's Create pull request can go on from it (only when a
  pull request was wanted; a push-only After Keep lets the copy go, and
  Create pull request still goes on from its branch). Known limit: a
  pushed branch whose pull request never opens (for example someone
  else pushed to it meanwhile) keeps its copy until a pull request opens
  from it. What is sent
  is the snapshot the Keep took in, never the folder as it is later. An
  item that has a pull request already is the person's to update. A
  Keep by Ovra (auto keep) or by the Coordinator on the person's words
  sends too, as the person's setting covers every Keep; those never
  take protected files in, so they never send them.
- What it remembers is the memory page of ADR 0034.
- The Coordinator's own answers always run on Opus at the message's
  effort (owner, 2026-12-07); there is no setting for it.
- When Claude hits its limit: Wait, or a template that builds on
  another agent (`More.at_limit`). While any Claude session of the
  project waits for its plan's reset (not a retry of a busy service), a
  new part the lead would start on Claude starts on that template
  instead, and the board says so. A template not ready falls back as
  usual; running parts are not moved. The row shows only once such a
  template exists.
- Reports: Each step (a `Said::Step` line when the lead of a task the
  Coordinator started finishes a step of its `set_steps` plan, not the
  last one, which the task's report covers), When a task ends (default),
  Once a day (a report of only finished work is written with `quiet`: it
  counts as read). Quiet hours (`HH:MM` to `HH:MM` in `More.time_zone`,
  which the UI sends): every report but one of an approval or a failure
  is quiet, a lead's steps are not said, and a board question that is
  not `must_answer` pushes to no phone. One `Said::Digest` line ("Since
  my last word, 3 tasks settled; 1 waits for you.") comes when quiet
  hours end, else at 09:00 in the person's zone. The digest's timer is
  in memory: after a restart the next quiet report sets it again.
  Desktop notifications are unchanged: they show only while the window
  is not in front, and the person is at the computer.

## 7. In words

Built: the project Coordinator answers with labels, not tools, so a
change in words is a `SET <key> <value>` line at the end of its answer
(keys `pace`, `computer`, `decides`, `parts`, `checks`, `reports`,
`quiet`, `check_in`, `leave_for_me`, `after_keep`, `at_limit`, `model`;
at most eight). Ovra keeps them as one `Said::Settings` line after the
reply, shown as a card with Apply. `coordinator.apply_settings {project,
id, time_zone}` makes them all as the setup page would (steps and More
settings first, so a refusal changes nothing), once, and writes
`Said::Applied`. The Coordinator never changes a setting itself;
`tools.json` is unchanged. The phone cannot apply them. Not yet: a
template made in words (its instructions in full on the card), and the
same keys for a task's lead through `request_settings_change`.

## Protocol

New domain `team` (`crates/core/src/protocol/team.rs`,
`ui/src/lib/protocol/team.ts`):

- `team.get {project}` -> `team.setup {templates, steps, pace, computer}`;
  each template carries `place` and `problem`.
- `team.save_template {project, place, template}`, `team.remove_template
  {project, place, name}`: Ovra writes `.ovra/agents/<name>.md` through
  `FsService` (create, or replace when the file is as the page read it).
- `team.set_steps {project, steps}`, `team.set_pace {project, pace}`,
  `team.set_computer {computer}`.
- Event `team.changed {project}`.

`spawn_agent` in `tools.json` gains `template` (security code: reviewer).

## Steps

1. Spec and ADR 0033 (this).
2. Protocol `team` (core + UI types), lands first.
3. Page (`ui/src/coordinator/setup/`): Decides, Access for new tasks,
   Pace, Computer, Who does what, Agents with the sheet; header word.
4. Core: templates (personal + `.ovra/agents`, trust), steps, `team.*`.
5. Core: `spawn_agent` `template`, provider per part, fallback, prompt,
   read-only researchers; lead role text. Reviewer.
6. Core: Pace caps, Computer levels in `slots` and `resources`.
7. Check before Keep.
8. More settings, one item per commit; words (`request_settings_change`).

Steps 3, 4 and 6 can run in parallel once 2 is on `main`.

## Tests

Core: template parsing and problems, project over personal, untrusted
project ignores `.ovra/agents`, `spawn_agent` with and without `template`
(fake runtimes per provider), fallback when a provider is not ready, access
never above the task, Pace caps, Computer thresholds (`judge`), check
before Keep holds auto-keep. UI: page states (empty, set up), sheet
validation, header word only off Balanced. e2e: More > Set up the
Coordinator, change Pace, add a template, back.
