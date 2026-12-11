# Gemini CLI and Codex as Ovra agents

Status: approved 2026-11-26 (the owner's 30-minute rule; the macOS
question answered by the owner, below); steps 8 to 10 of
`docs/research/provider-agnostic.md` (migration plan), under ADR 0011 (all
six decisions accepted as recommended). Builds on the generic ACP adapter
(`docs/specs/acp-adapter.md`, on `main`).

## Problem

The ACP adapter runs a scripted fake agent in tests, but no person can
start a real one: the core knows only `AgentKind::Claude`, nothing routes a
session to `AcpAgents`, and ADR 0011 lets an agent without an enforced
policy run only in isolated mode, which today only a coordinator can start.

## Goals

- A person starts a Gemini CLI or Codex session from the task form, in its
  own worktree, and reviews its work in Reviews with Keep and Discard, as a
  worker's.
- Settings > Agents shows one card per provider: found or not, its version,
  signed in or not, and what to do, in that vendor's own words.
- Claude sessions do not change.

Not goals here: Gemini or Codex as coordinator, direct or research
sessions, accounts other than the default one, resume, usage and cost, a
macOS sandbox (see "Open question").

## Spike (2026-11-26)

- `gemini --acp` (0.71.1, Apache-2.0) answers `initialize` with
  `protocolVersion: 1`, `loadSession`, stdio, http and sse MCP servers, and
  four auth methods (Google login, Gemini API key, Vertex AI, gateway).
  Without a sign-in `session/new` answers `-32000 "Gemini API key is
  missing or not configured."`.
- `codex-acp` (0.16.0, Zed's adapter, Apache-2.0; standalone, links Codex
  itself) answers `initialize` with v1, `loadSession`, session list,
  resume and close, auth methods ChatGPT login, `CODEX_API_KEY` and
  `OPENAI_API_KEY`; without a sign-in `session/new` answers `-32000
  "Authentication required"`. State lives in `CODEX_HOME` (`~/.codex`).
- Both are the vendors' own programs, which the person installs and signs
  in to themselves (`gemini`, `codex login`). Ovra never installs them,
  never reads their credential files, and never calls ACP `authenticate`.

## Design

1. **Providers.** `AgentKind` gains `Gemini` and `Codex`. A router
   `AgentRuntimes` in `ovra-core` holds one runtime per provider, forwards
   `start`, `setup`, `project_config` and `tool_call` by provider, and
   joins `providers()`. The daemon and app build it from `ClaudeCli` and
   `AcpAgents` (new edges in `scripts/crate-graph.json`). `setup` takes the
   provider; `AgentSettings.paths` keeps a chosen executable per provider
   next to `claude_path`.
2. **What the core refuses.** A provider without `enforced_policy` starts
   no direct session; one without `ide_tools` and `read_only_role` no
   coordinator; research and other accounts only where the capabilities
   say so. Each refusal names the provider and what to do instead.
   Exception (2026-12-07, owner's pick): where agents run without a
   sandbox (a Mac with its sandbox off), an ACP provider reports
   `folder_when_allowed`, and a direct session starts once the project's
   switch is on: the `AgentsInFolder` auto rule, which the task box turns
   on with "Allow in this project" beside the sentence that only the
   agent's own asking holds it there. The core then starts it with
   `outside_sandbox`. Linux and Windows wait: there Claude's sign-in is a
   plain file such an agent could read.
3. **One agent in its own copy.** `orchestration.start` takes `agent`
   (default `claude`) and `solo`: a solo task has no coordinator and one
   worker, `agent`, started at once in a worktree on branch
   `ovra/<task>/agent`, with the person's prompt. Once the task has a
   name (the agent's after its first turn, or the person's), the branch
   takes it once, `ovra/<task>/fix-the-export-button`, unless it was
   pushed or published (2026-12-11, from Orca; `branch_name.rs`). It is reviewed, kept,
   discarded, cleaned up and capped like any worker. `Task.coordinator`
   becomes optional (`null` for a solo task). The task form gets a fourth
   mode, "Separate copy", and an agent picker shown only when more
   than one provider is ready; for a provider that can only run isolated,
   the form offers only that mode and says why in one line. Claude can use
   the mode too.
4. **Descriptors.** In `ovra-acp-client`, as data:
   - Gemini: program `gemini`, args `--acp`, home folder `.gemini`
     (read-only, with `tmp/`, `history/`, `projects.json` and the MCP
     servers' OAuth tokens, `mcp-oauth-tokens.json` and
     `mcp-oauth-tokens-v2.json`, private to the session, and its sign-in
     files rewritable for token refresh), variables `GEMINI_API_KEY`,
     `GOOGLE_API_KEY`, `GEMINI_MODEL`, `GOOGLE_GEMINI_BASE_URL`,
     `GOOGLE_CLOUD_PROJECT`, `GOOGLE_CLOUD_LOCATION`,
     `GOOGLE_GENAI_USE_VERTEXAI`, `GOOGLE_GENAI_USE_GCA`, hosts
     `generativelanguage.googleapis.com`, `cloudcode-pa.googleapis.com`,
     `oauth2.googleapis.com`, `www.googleapis.com` (token refresh and
     user info), plus Vertex's regional host when its variables say so.
   - Both write lock, temporary and database files right in their home
     folder, so the Linux sandbox shows it as a private layer (`layered`):
     its entries bound back read-only, its sign-in files writable, what
     the agent adds lost with the session. A bare program name is looked
     up on the login shell's `PATH` before the sandbox wraps it.
   - Codex: program `codex-acp`, no args, home folder `.codex` with
     `sessions/`, `log/`, `tmp/`, `shell_snapshots/`, its databases, its
     prompt history `history.jsonl` (one file for every project) and the
     MCP servers' OAuth tokens `.credentials.json` private, and `auth.json`
     rewritable, variables `OPENAI_API_KEY`, `CODEX_API_KEY`,
     `OPENAI_BASE_URL`, hosts `api.openai.com`, `chatgpt.com`,
     `auth.openai.com`.
   - The API key variables are passed into the sandbox, as Claude's
     `ANTHROPIC_API_KEY` is: each is the person's own key for that
     agent, which it signs in with when the person chose a key over the
     vendor's login, and its usage is billed to that key's account. Each
     session gets only its own provider's variables, never another
     provider's key or any other secret. The netproxy gets each provider's
     base list, so a Gemini session cannot reach Anthropic or OpenAI.
5. **Setup and sign-in.** `setup` runs `<program> --version` outside the
   sandbox and reports `NotFound`, `Broken` or `Ready`. Sign-in is learned
   from the agent: a `session/new` error that says it needs a login ends
   the session as failed with the vendor's sign-in hint ("Run `gemini` in
   a terminal once and sign in", "Run `codex login`"), and the provider's
   card turns `SignedOut` until the next successful start.
6. **Rules files.** Each provider's card in Settings > Agents says which
   file it follows in a project: Gemini `GEMINI.md`, Codex `AGENTS.md`
   (Claude's setup already says `CLAUDE.md`). Ovra never writes rules
   files. An untrusted session keeps Gemini's and Codex's project settings
   off (below); the trust card shows them (`crates/acp-client/src/project.rs`).
7. **IDE tools for ACP agents (MCP bridge).** A worker's tools reach an
   ACP agent as a stdio MCP server named `ovra` in `session/new`: Ovra's
   own program (the daemon or the app, the one already bound into the
   sandbox as its helper) started as `--ovra-mcp-bridge <socket>`, which
   the agent starts inside its sandbox. Each session gets a folder of its
   own, `ovra-mcp-<random>` with mode 0700 in the temporary folder, bound
   read-only into that session's sandbox only, and a Unix socket `s` in it.
   The bridge sends the session's random 256-bit token (`OVRA_MCP_TOKEN`,
   in the server's `env`) as its first line, then relays its stdio. The
   server compares the token in constant time and answers nothing on a
   connection without it; a line over 4 MiB ends the connection. Every
   message goes to the core as that session, with its role
   (`AgentHost::call_ide`), exactly as Claude's do. The folder is removed
   and the server stopped when the session ends. Only on Linux for now (`ide_tools`
   is off elsewhere: the macOS sandbox does not yet let an agent connect
   to the socket, a `platform:macos` change), so such a worker runs without the tools and its
   turn's end asks for review). Implemented in `crates/acp-client/src/bridge.rs`;
   `tests/security` checks that a sandbox reaches its own bridge and
   cannot see another session's.

After the first real runs (2026-11-26): Gemini reads the project's
`.gemini/settings.json` (MCP servers, hooks) unless it counts the folder
as untrusted, so an untrusted session gets `GEMINI_CLI_TRUST_WORKSPACE=false`,
which wins over Gemini's own folder trust. Codex loads `.codex/config.toml`
for folders the person trusted in Codex itself, a worktree of such a
repository too, and no flag or variable turns that off: in a project Ovra
does not trust, Codex refuses to start while the work dir, or a folder above it up to
its repository's root, has `.codex/`, and says to trust the project.
The trust card lists what `.gemini/`, `.env` (Gemini reads it) and
`.codex/` in the project, or in a folder above it up to its repository's
root (never the home folder, where the agents keep their own), would
load: MCP servers (a kind of their own, which runs code; secrets in their
arguments and URLs masked), hook, tool and `notify` commands, what skips
approvals (`tools.allowed`, `defaultApprovalMode`, `approval_policy`,
`sandbox_mode`), variable names from `.env` files (never values),
commands, extensions, policies, skills and the names of other settings.
The trust fingerprint covers every file under them by content, with each
field length-prefixed, and every link's target. A link pointing inside
the repository is followed as the agent follows it; one pointing out of it
counts by its target only (the sandbox keeps agents from writing there).
Past 10,000 entries, 64 MiB or 8 folders deep the fingerprint is new each
time, so such settings are never trusted. A project with none of these
keeps the fingerprint it had.

## macOS

ACP agents run only inside Ovra's sandbox, and macOS has none yet, so on a
Mac Gemini and Codex refuse to start. The owner chose (2026-11-26) to build
a macOS sandbox (Seatbelt) as its own `platform:macos` task, which will
also sandbox Claude on a Mac, over letting them run there with only their
own built-in sandbox.

Decided 2026-11-26: the owner chose Ovra's own macOS sandbox
(`docs/specs/sandbox-macos.md`). Until it is verified on a Mac it reports
itself unavailable, so Gemini and Codex still refuse there.

## Tests

- Core: the router sends each session to its provider and refuses unknown
  ones; direct and coordinator starts are refused without the capability;
  a solo task starts one worker, reviews, keeps and cleans it.
- `ovra-acp-client`: descriptor snapshots (lists, hosts), the sign-in
  error mapping, setup against fake programs.
- Netproxy: each provider's base list (snapshots).
- UI: the picker shows only with two ready providers; an isolated-only
  provider offers only "Separate copy"; Settings > Agents cards.
- e2e: a solo task with the fake ACP agent, from the form to Keep.

## Size

About eight commits of under ~400 lines: protocol and services, router and
refusals, solo tasks, descriptors and netproxy lists, setup and sign-in,
UI form and Settings, rules files, then the bridge with its review.
