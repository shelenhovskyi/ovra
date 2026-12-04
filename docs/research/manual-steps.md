# Places where the person acts by hand

Audit for `docs/vision.md` ("every place where the person must do something
by hand is a bug"), 2026-12-04. Each row says what the person does today,
whether only they can do it, and what fixes it. Update the status as fixes
land; remove a row once the person no longer acts there.

Status: **done**, **in work** (another task is building it), **open** (no
one builds it yet), **keep** (only the person can do it; one press where
they already look).

## Found in real use

| # | What the person does by hand | Status and fix |
|---|---|---|
| 1 | Presses Keep, "Use the copy's version" or "Keep mine" for each part, and settles clashes between parts | in work: Keep merges what git merges cleanly; parts' work is kept automatically when ready and checked (`docs/specs/auto-keep.md`) |
| 2 | Runs `git diff` or `git checkout` the task's coordinator named | in work: the coordinator has no shell, so it hands such steps to a part, never to the person (`agents/roles/coordinator.md`) |
| 3 | A part ignored a permission the person gave through the coordinator | in work: the person's words reach the part verbatim as theirs (ADR 0025) |
| 4 | Runs a project command (`/opsx:verify`, archive), a prompt in another project, discards an empty review | in work: commands through a part, other projects through `start_task`, a review without changes closes itself |
| 5 | Answers parts' questions directly, in English, and the answer did not wake the part | done: the answer wakes the part (cd55f50); parts ask in the person's language; parts' questions now go to the task's coordinator first (ADR 0027) |
| 6 | Types text in the Simulator, installs a build, signs in to a test account | partly done: `simulator_type` and `simulator_key` with AXe; open: a part installs and launches the build itself (`xcrun simctl install` within the task's boundary), and a test account's password from Secrets typed without the agent seeing it |
| 7 | Answers a stream of permission requests | in work: the task boundary enforced by the OS sandbox plus the task's agreement (ADR 0026); Bypass exists |
| 8 | A task stopped at its limit of parts | in work: only parts with work not yet kept count |
| 9 | Approves only after opening the Parts tab | in work: approvals answered in the conversation |
| 10 | Cannot see background runs, so waits or asks | in work: an agent's background processes are shown |
| 11 | Goes to Settings to change what a task needs | in work: a card in the conversation changes the setting with one press |

## Found in the code, not yet met

| # | What the person does by hand | Status and fix |
|---|---|---|
| 12 | A part whose turn ended cannot be messaged by the coordinator: "only the person can resume it" | open: the coordinator resumes its own task's ended parts (`send_message` to an ended part resumes it, within the task's limits) |
| 13 | A part's copy setup failed: the person presses Retry or Start anyway | partly done: the coordinator can `spawn_agent` the same name again to retry; open: its note says the setup failed and why, so it retries or starts without the step by itself |
| 14 | A task's lead ended its turn in an error that is not a passing one: the person presses Retry | partly done: one automatic retry of passing failures; keep for others (the person sees why) |
| 15 | The project moved on while a part worked: the person presses "Bring in project changes" | open: when the copy merges cleanly, Ovra brings the changes in itself before it keeps the work; only clashes reach the person |
| 16 | A question for the person waits forever unless they turned on "answer with the recommendation after 30 minutes" | keep for now: the coordinator answers what the project's rules settle (by_rules); turning the 30-minute rule on by default is the owner's choice |
| 17 | The coordinator asks the person to open a folder Ovra does not list | keep: one press to add the project, offered on the question card |
| 18 | Each push waits for a press unless a project rule allows it | in work: a push grant in the task's agreement (ADR 0026) |
| 19 | A site the agent's browser opens waits for the person to allow it | in work: a site grant in the task's agreement (ADR 0026) |
| 20 | "Set up a dev server" in Preview opens a form the person fills | open: the coordinator or a part writes `.ovra/servers.json` from the project's scripts and asks only to confirm the command |
| 21 | Trust a project, sign in to Claude, install AXe, sign in inside the sandbox | keep: only the person's account or machine; each is one press where the task stops |
| 22 | Keep or Discard when the person chose to review each task, a `must_answer` question, Allow on a security loosening | keep: the person's own decisions by design |
