# 0035. Parts in the cloud through the person's own `claude --cloud`

- Status: accepted (owner, 2026-12-06: "build the cloud sessions feature"
  after the research page, option 1)
- Date: 2026-12-06
- Extends: ADR 0011 (providers), ADR 0033 (templates); uses ADR 0010
  (pushes through the person's `git`)

## Context

Ovra's agents run on the person's computer or on a remote machine over
SSH (ADR 0016). The owner asked for the Coordinator to hand work to cloud
agents. Claude Code's own CLI can start a cloud session (`claude --cloud`)
on the person's subscription, queue messages into it and push its work to
a branch on GitHub. It has no status or transcript read without a browser.
Other cloud agents (Codex cloud, Copilot, Jules, Cursor, Devin) were
compared on the research page; Claude goes first because every Ovra user
already has its CLI and sign-in. Details: `docs/specs/cloud-parts.md`.

## Decision

- A new provider `claude_cloud` ("Claude in the cloud"), served by the
  Claude runtime with the person's unmodified `claude`. It only builds
  parts named by a template; never a lead, checker, solo or direct session.
- Its work returns through git, not through a transcript: Ovra pushes the
  part's base, the cloud session pushes its own `claude/…` branch, and Ovra
  finds it by the session id in its commits and fetches it into the part's
  own copy. A commit trailer (`Ovra-Part: done | question`) ends a turn or
  asks the lead.
- Off by default, per project, in the Coordinator's setup: the code leaves
  the computer (an owner-approved loosening of "what leaves this
  computer"). Only for repositories on github.com.

## Consequences

- Reviews, Keep and the check before Keep need no change; the cloud part's
  conversation shows Ovra's lines and commit messages, with a link to the
  session's page.
- Ovra's access levels and approvals do not govern the cloud session; its
  only way into the project is its copy and Keep.
- Further cloud providers (Codex cloud first) follow the same shape: a
  provider id, a start command, follow-ups, results as a branch or diff
  into the part's copy.
