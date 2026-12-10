# 0041. Ovra hosts MCP Apps and holds the project's stdio servers

- Status: accepted (owner 2026-12-10: took "MCP Apps", then "yes, as in the spec"; spec
  `docs/specs/mcp-apps.md`)
- Date: 2026-12-10
- Amends: `docs/specs/project-mcp.md` (who starts a stdio server),
  ADR 0008 (frames from `http://localhost:*`, no change to the CSP)

## Context

MCP Apps (`io.modelcontextprotocol/ui`) gives a tool its own HTML screen,
which the host draws in a sandboxed frame and lets call the server back.
`claude -p` neither draws screens nor passes on what a host needs: the
tool's `_meta.ui`, the result's `structuredContent`, and a connection the
screen can call through. Ovra can host them only if it is the server's
MCP client.

## Decision

- Ovra passes each turned-on stdio project server to `claude` as an `sdk`
  server of the same name and relays its `mcp_message`s to a server
  process Ovra starts, wrapped like the session's `claude` but without
  Claude's own state (login files, provider keys). Tool names, rules and
  the activity log stay as they are. HTTP servers stay with `claude`
  (text only) for now.
- Ovra declares the UI extension, hides tools not meant for the model,
  and serves each screen from a loopback origin of its own per session
  and server, with a CSP header built from the screen's declared `https`
  hosts. This stands in for the extension's "sandbox proxy" frame: the
  separate origin and the CSP do the same. The UI frames it with
  `allow-scripts allow-same-origin allow-forms` and no feature
  permissions.
- A screen runs by itself only where the agent's network is open; where
  the netproxy limits it, the person's press shows it.
- A screen's tool and resource calls are checked and decided in the core:
  the project's deny rules, then the person's saved Always allow, else
  the approval card, which names the screen. The access level does not
  approve them. A screen's message becomes a draft in the reply box.

## Consequences

- Third-party scripts run in Ovra's window and can send what their
  server hands them to the hosts they declared (and, past any CSP, over
  WebRTC or DNS), outside the netproxy: the owner's accepted loosening.
- Ovra, not `claude`, starts the project's stdio servers; a bug in the
  relay breaks those servers for agents, so it is tested with fake
  servers at the crate seam. The server's `/tmp` is no longer
  `claude`'s on Linux.
- Server requests `claude` would have handled (`elicitation`) are
  refused, `roots/list` is answered by Ovra, and `tools/list_changed`
  waits for the next session.
