# Parts in the cloud: Claude cloud sessions as a template's agent

Status: the owner asked to build it on 2026-12-06 ("let's build the
cloud sessions feature") after the research page
(`/mnt/project-files/ovra/cloud-agents/`, option 1). ADR 0035. Builds on
ADR 0006 (the person's own `claude`), ADR 0010 (pushes through the
person's `git`), ADR 0011 (providers), ADR 0027 (parts ask the lead) and
ADR 0033 (templates).

## Goal

The Coordinator can hand a part to a Claude cloud session: it runs on
Anthropic's machines on the person's own plan, keeps going while the laptop
sleeps, and its work comes back into the part's own copy, so Reviews, Keep
and the check before Keep work as for any part. The person turns it on per
project once, in the Coordinator's setup; after that nothing asks.

Not in scope: Codex cloud, Copilot, Jules, Cursor, Devin (later providers
of the same kind), a cloud lead, cloud solo tasks, repositories not on
GitHub, reading the cloud session's own conversation.

## Facts (Claude Code 2.1.337, docs 2026-12)

- `claude --cloud "<task>"` makes a new cloud session for the current
  directory's GitHub remote at the current branch; local commits must be
  pushed first. It prints the session id and its claude.ai URL.
- `claude -p "<text>" --cloud <id> --output-format json` queues a message
  into it and exits: `{ok, session_id, url}` or `{ok: false, error}`.
- It needs a claude.ai subscription sign-in (not an API key), the
  organization's `allow_remote_sessions`, and the Claude GitHub App on the
  repository to clone and push. Without the App the CLI uploads a bundle of
  the repository and the session cannot push back: Ovra refuses then.
- It counts toward the plan's limits; the machine costs nothing extra.
  Network is Limited by default; keys live in the cloud environment.
- The CLI has no status or transcript read: only the interactive
  `--teleport`.
- Spike on the owner's Mac (2026-12-06, Claude Code 2.1.337): creation
  waits for nothing and ignores `--output-format json`; it prints
  `Created cloud session: <title>`, `View: https://claude.ai/code/session_<id>?…`
  and `Resume with: claude --teleport session_<id>`. Asked to push to the
  branch it was cloned at, the session pushed to its own
  `claude/<title-slug>-<6 characters>` instead, one commit on the cloned
  commit, with the trailers `Claude-Session: https://claude.ai/code/session_<id>`
  and the asked `Ovra-Part: done`.

## 1. Turning it on

- The Coordinator setup page (`ui/src/coordinator/setup/`) gets one row
  under Who does what: **Parts in the cloud**, Off by default. Turning it
  on shows one sentence once: "Parts you send to the cloud take this
  project's code to GitHub and to Anthropic's cloud." It is kept per
  project with the team (`Setup.cloud: bool`).
- On only when the project's `origin` is on github.com; otherwise the row
  says why and stays off.
- The setting is listed in Settings > Access "What leaves this computer"
  while any project has it on.

## 2. A template that runs in the cloud

- `AgentKind` gains `ClaudeCloud` (wire `claude_cloud`), display name
  "Claude in the cloud". Its capabilities: `resume` only (messages reach a
  running session); no approvals, policy hook, IDE tools, interrupt,
  deltas, usage or cost.
- A template's agent may be `claude_cloud` with `does: builds`; model and
  effort do not apply ("Its own setting"). The template sheet offers it only
  while the project's switch is on.
- A part whose template says `claude_cloud` in a project with the switch
  off falls back as ADR 0033 says (the template's fallback, else Claude here) and the board says why.
- Never a lead, a checker, a solo task or a direct session.

## 3. How a cloud part runs

1. Ovra makes the part's copy as for every part (branch
   `ovra/<task>/<name>` at the task's base).
2. It pushes the copy's base commit to `origin` as `ovra/<task>/<name>`
   through the forge (new branch, never forced, no hooks), since the cloud
   clones what is on GitHub. The push is the person's consent from step 1;
   it is written in the activity log.
3. The runtime runs `claude --cloud` in the copy with the part's prompt and
   Ovra's note (below), and keeps the session id and URL on the part.
4. A watcher lists the remote's `claude/*` branches through the forge: at
   1 min, then every 2 min, every 5 min after 30 min, and stops after 12 h
   with a board note. A branch whose head it has not seen is fetched; the
   one whose commits name the part's session (`Claude-Session` trailer)
   is the part's, and every later look fetches only it. When it moved,
   Ovra fast-forwards the copy to it (the copy has no local agent, so it is
   clean) and the part's changes show in Reviews.
5. Ovra's note asks the cloud session to commit and push and to end the message of its last commit with one trailer line:
   `Ovra-Part: done`, or `Ovra-Part: question` with the question as the
   commit body. `done` ends the part's turn (the part asks for review as
   any part does); `question` goes to the lead as the part's question
   (ADR 0027). Commit messages are untrusted text, escaped as agent text
   is.
6. Messages to the part (the lead's answers, `send_message`, the person's
   words) go with `claude -p … --cloud <id>`; the watcher speeds up again.
7. Stop sends "Stop now: commit and push what you have with
   `Ovra-Part: done`" and stops watching; what the session pushes later
   stays on its branch, a link away. The session
   itself ends on Anthropic's side (archive on claude.ai).

## 4. What the person sees

- The part's row names its agent, "Claude in the cloud", as for Codex.
- The part's conversation shows Ovra's lines ("Started in the cloud ·
  Open", "Pushed 3 commits", the commit messages) instead of a
  transcript. **Open** opens the session's claude.ai page.
- Its changes, Keep, Discard and the check before Keep are as for any part.

## 5. Security

- What leaves: the part's copy at its base, as a branch on the person's
  own GitHub remote, and whatever the cloud session reads. Nothing of
  Ovra's secrets, environment or Claude login goes there; `--cloud` signs
  in through the person's own CLI (ADR 0006 holds: unmodified binary, no
  tokens read).
- Ovra's access levels do not run in the cloud. The part's work reaches the
  project only through its own copy and Keep; protected files still wait
  for the person; the part never touches the main checkout.
- The forge pushes only `ovra/` branches, never forced and without hooks;
  it fetches only `claude/` branches of `origin`, into Ovra's own refs.
- Code in `crates/forge` and the runtime's command line are security code:
  an independent reviewer decides.

## Steps

1. Protocol and data: `AgentKind::ClaudeCloud`, `Setup.cloud`, provider
   info, fallback rules, UI types. Tests: snapshots of the provider list,
   fallbacks.
2. Runtime (`crates/agent-runtime`): the cloud command lines, parsing the
   id, follow-ups; a fake for tests. Waits for the spike.
3. Core (`orchestration/cloud.rs`): push at start, the watcher, trailers,
   messages, stop, board notes. Fake forge and fake runtime tests.
4. UI: the setup row, the template's agent option, the part's lines and
   Open.
5. Independent security review; `just test && just e2e && just lint`.
