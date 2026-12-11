# Architecture decision records

One decision per file: `NNNN-short-title.md`, numbered in order. Agents read
the relevant ADRs before changing code. Writing a new ADR, or deviating from
one, is a question for a human. Template: `0000-template.md`.

An ADR that changes an earlier ADR or a spec says so in an `- Amends:` field
(or an `## Amends` section), and the earlier one names it in its header:
`- Amended by: ADR NNNN (...)` for an ADR, `> Amended by ADR NNNN (...).`
for a spec. Read an amended ADR together with its amenders.
`scripts/check_docs.py` (in `just check`) fails when a mark is missing or
this list leaves out an ADR.

- [0001](0001-record-decisions.md) Record architecture decisions as ADRs
- [0002](0002-core-without-ui.md) Logic in a UI-free Rust core; Tauri and the browser are thin shells (amended by 0040, 0043)
- [0003](0003-headless-mode-security.md) Headless mode is loopback-only and token-protected (amended by 0014, 0016, 0040)
- [0004](0004-claude-via-agent-sdk.md) Run Claude through the Claude Agent SDK in a sidecar (sidecar superseded by 0006)
- [0005](0005-direct-mode.md) Direct mode: one agent may work in the main checkout (amended by 0020)
- [0006](0006-claude-via-installed-cli.md) Run Claude through the user's installed `claude` CLI
- [0007](0007-language-servers-in-the-sandbox.md) Language servers run only for trusted projects, in the sandbox
- [0008](0008-managed-servers-and-loopback-grants.md) Managed servers in sandbox pods, reached through loopback grants (amended by 0041)
- [0009](0009-agent-browser.md) The agent browser is a sandboxed Chromium driven over a CDP pipe
- [0010](0010-pull-requests-through-the-users-gh.md) Pull requests through the user's installed `gh` (amended by 0045)
- [0011](0011-agent-providers.md) Agents from more than one vendor behind one neutral model
- [0012](0012-task-board.md) A task board for agents of one task (amended by 0022, 0042)
- [0013](0013-research-sessions.md) Research sessions: read-only agents with their own cap
- [0014](0014-phone-companion-over-the-lan.md) A phone companion over the LAN
- [0015](0015-quiet-mode.md) Quiet mode: contained actions run without asking (amended by 0019, 0026)
- [0016](0016-remote-machines-over-ssh.md) Remote machines over the person's own SSH (amended by 0040)
- [0017](0017-scheduled-tasks.md) Scheduled tasks: agents that start at times the person set
- [0018](0018-tasks-across-repositories.md) A task may change several repositories (amended by 0042)
- [0019](0019-access-levels-and-full-access.md) Access levels per task, and full access (amended by 0024, 0026, 0032)
- [0020](0020-the-board-is-home.md) The board is home: three places
- 0021, a project holds several repositories, was never written.
- [0022](0022-one-needs-you-list.md) One "needs you" list
- [0023](0023-ios-simulator-through-xcode-tools.md) The iOS Simulator through Xcode's own tools
- [0024](0024-bypass.md) Bypass: a level where nothing asks (amended by 0026, 0032)
- [0025](0025-the-persons-words-through-the-coordinator.md) The person's words reach a part through the Coordinator (amended by 0042)
- [0026](0026-task-boundary.md) The task boundary: the sandbox decides, not the command's text (amended by 0032)
- [0027](0027-parts-ask-through-the-coordinator.md) Parts ask the person through their task's coordinator (amended by 0042)
- [0028](0028-the-coordinator-as-a-partner.md) The Coordinator as a partner: one conversation, a journal, how much it decides (amended by 0038, 0042)
- [0029](0029-long-runs-owned-by-ovra.md) Long runs owned by Ovra
- [0030](0030-the-lead-settles-reviews-on-the-persons-words.md) A task's lead keeps or discards its parts' work on the person's words
- [0031](0031-extensions-give-data-ovra-draws.md) Extensions give data; Ovra draws it, and their own code runs only isolated
- [0032](0032-auto-level.md) Auto: Claude's auto mode decides, switches widen it
- [0033](0033-agent-templates-and-who-does-what.md) Agent templates and who does what
- [0034](0034-plan-and-memory.md) Plan and memory: notes and a plan the Coordinator keeps, the person corrects (amended by 0037)
- [0035](0035-parts-in-the-cloud.md) Parts in the cloud through the person's own `claude --cloud`
- [0036](0036-code-mode.md) Code mode: agent scripts call Ovra's tools through Monty
- [0037](0037-notes-by-subject-and-lessons.md) Notes by subject, and lessons the person can discard
- [0038](0038-groups-of-projects-and-home.md) Groups of projects, read only projects, and Home (amended by 0042)
- [0039](0039-later.md) Later: work kept for later, started by the person
- [0040](0040-the-core-in-a-background-process.md) The core runs in a background process of its own
- [0041](0041-mcp-apps.md) Ovra hosts MCP Apps and holds the project's stdio servers
- [0042](0042-task-graph-and-living-spec.md) One task graph, run by a scheduler, and a living spec per task
- [0043](0043-core-split-into-crates.md) The core is split into crates by layer
- [0044](0044-signed-updates-in-the-background.md) Signed updates in the background, Stable and Beta
- [0045](0045-tasks-land-as-pull-requests.md) Tasks land as pull requests, merged under an agreement
