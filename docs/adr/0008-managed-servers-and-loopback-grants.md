# 0008. Managed servers in sandbox pods, reached through loopback grants

- Status: proposed
- Date: 2026-11-25
- Amended by: ADR 0041 (Ovra hosts MCP Apps and holds the project's stdio
  servers)

## Context

The owner wants dev servers that Ovra runs for the person and for agents,
and agents that test against them on localhost. Today the netproxy refuses
loopback, because the machine's loopback holds Ovra's own daemon, Docker,
databases and debug ports, and a port number says nothing about who
listens on it (research, 2026-11-25: Cursor CVE-2026-61613, Docker
CVE-2025-9074, DNS rebinding against Ollama and dev servers). The owner
approved loosening the netproxy for this feature only, kept minimal and
audited.

## Decision

- Servers run sandboxed, one pod (own network and PID namespaces) per work
  dir, defined by the person in `.ovra/servers.json`, a protected path.
- A pod listens on nothing on the host. A helper exposes each defined port
  as a Unix socket in a folder Ovra owns.
- A session's netproxy reaches `localhost:P` only through a grant the core
  holds while a server of the session's own work dir is ready on `P`, and
  only by connecting to that pod's socket. Every other loopback and private
  address stays refused. The exact rule is in
  `docs/specs/servers-and-browser.md`.
- A forwarder in the agent's sandbox makes `localhost:P` work for clients
  that skip the proxy, through the same rule.
- Only the person can open a server on the host's loopback.

## Consequences

- Agents never see the host's loopback, so the daemon and other local
  services stay out of reach.
- Two worktrees run the same server on the same port without a clash.
- Servers exist only where a sandbox does (Linux first). Elsewhere
  `servers.*` answers `unavailable`.
- A new crate, `crates/servers`, and new `SandboxProfile` fields.
- A grant lets an agent send anything to its own server, which runs project
  code it can edit anyway.

## Amendment (2026-12-03): no sandbox on macOS yet

The owner chose (decision card, 2026-12-03) that on a system without a
sandbox where `DevServers::runs_unsandboxed` (macOS, until its sandbox is
verified) servers run anyway, without one: the pod's process runs as the
person, with no netproxy, and its servers listen on the host's loopback.
Only the person's own start and agents at Full access (which already run
as the person) may start one; any other agent gets `unavailable`.
`ServerInfo.host_url` marks such a server; Preview shows it in a frame
(Tauri CSP `frame-src http://localhost:*`, `sandbox` attribute, another
origin than Ovra's; the PDF view draws pages with PDF.js into canvases, so
`blob:` frames, allowed for a day on 2026-12-10, are refused again) beside "Open in browser". With a sandbox nothing
changes: pods never run without it. Never on a remote machine, where
`localhost` names another computer.

## Amendment (2026-12-06): Windows without pods

The owner approved `docs/specs/auto-level.md` (ADR 0032), whose default 7
is "dev servers on Windows as on macOS". Windows has no sandbox for
servers and no Unix sockets to drive a pod over, so `ovra-servers` there
runs no pod: `runs_unsandboxed` is true, and each server or setup step the
core asks to run without a sandbox (`PodSpec::unsandboxed`: the person's
starts and agents at Full access or Auto, as above) is a plain process in
its folder, reached on the loopback, its process tree ended with
`taskkill /T` (`crates/servers/src/direct.rs`). Anything else is refused.

## Amendment (2026-12-07): static pages without a server

A task that makes a plain web page needs no dev server: `ovra-servers`
also serves work dirs read only for Preview (`DevServers::pages`,
`servers.page`): a loopback listener per work dir (an origin of its own)
with an unguessable path, no dot names, no symbolic links and its own
`Host` only (`docs/specs/servers-and-browser.md`, "Static pages").
Where an agent of the project runs in a sandbox that limits its network,
a page runs no script and shows only in the app's frame, so nothing an
agent wrote gets past its netproxy; elsewhere its scripts run and it
reaches the web, as the agents do. Nothing reaches a page but the UI
that asked for its address.
