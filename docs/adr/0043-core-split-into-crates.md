# 0043. The core is split into crates by layer

- Status: accepted (owner, 2026-12-10: "split the core into crates:
  protocol, orchestration, agents, policy, and the services by domain")
- Date: 2026-12-10
- Amends: ADR 0002 (the protocol and the service seams are crates of
  their own beside `ovra-core`)

## Context

`ovra-core` held 193 000 lines in one crate: the protocol (15 000),
orchestration (63 000), agents (30 000), policy (11 000), and the service
traits and fakes in two files of 5 000 and 3 000 lines that every task
touching an OS seam had to edit in turn. Any edit rebuilt the whole crate
and reached every crate that depends on it, so `just gate` ran clippy on
33 crates and the tests of all of them for a change in one orchestration
file.

Most of those crates need little of the core. Of the 30 other crates,
27 use only `protocol`, `services`, `fakes` and a few path helpers; only
`daemon`, `app`, `mcp-server` (`Core` in `IdeTools`) and `remote`
(`Core` in `RemoteAccess`) need the core itself.

## Decision

The core is layered, each layer a crate that the next one depends on:

1. `ovra-protocol`: requests, responses and events, one module per
   domain. No workspace dependency. `ovra-core` re-exports it as
   `protocol`, so `ovra_core::protocol::...` keeps working.
2. `ovra-services` (next): the service traits, one file per domain, their
   in-memory fakes (`fakes` feature), and the small helpers they need
   (`path`, `child_path`, `protected`, `no_prompts`, `plugin_parts`, the
   SSH and extension-manifest types). OS-facing crates depend on it and
   on `ovra-protocol`, not on `ovra-core`, so a core edit no longer
   reaches them. The core handle in `NetReporter` became a seam
   (`NetCore`) that `ovra-core` implements. The traits that name other
   core types (`AgentRuntime` with `AgentHost`, `LanguageServers` with
   `ServerHost`, code mode, `RemoteAccess` with `Core`) stay in the core's
   `services` module for now; each moves when it gets a seam of its own,
   so `agent-runtime`, `acp-client`, `lsp`, `mcp-server` and `remote`
   keep their edge to `ovra-core` until then.
3. `ovra-core`: state, request handling, agents, policy, orchestration.
4. Later, `policy`, `agents` and `orchestration` as crates of their own.
   Today they call each other both ways (agents to orchestration 65
   references, orchestration to agents 124, policy to both) and all of
   them take `&Core`, so each move first needs its cycle cut, one at a
   time, after the task graph's scheduler (ADR 0042) settles what
   orchestration owns.

Rules that come with it:

- Each step is a move: no behaviour changes in the same commit. Where
  Rust needs a code change to cross a crate (an inherent method on a type
  that moved, `pub(crate)` that must become `pub`), the commit says so.
- The service traits and fakes stay one file per domain; a task edits
  its domain's file only.
- `scripts/crate-graph.json` lists the new edges; the new crates get the
  same `banned` list as `ovra-core`.

## Consequences

- A change in orchestration, agents or policy reaches `ovra-core` and the
  seven crates above, not 33.
- Parallel tasks that add a service method no longer queue on one file.
- Paths outside the core stay the same through re-exports; moving
  callers to the new crates' own names is done crate by crate.
- `agent-runtime`, `acp-client`, `lsp`, `mcp-server`, `remote`, `daemon`
  and `app` keep depending on `ovra-core`: the first five until their
  traits stop naming core types.
