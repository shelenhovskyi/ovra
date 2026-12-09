# Language servers (LSP)

Status: approved by the owner on 2026-11-25 (research
`git-lsp-gaps.md`, section 2). Decision record: ADR 0007. Builds on
`docs/specs/security.md` (the sandbox) and ADR 0006 (project trust).

## What the person gets

Code navigation is off for every language until the person turns it on
for that language, as Zed offers a language's extension: Ovra ships syntax
colours (tree-sitter grammars for 20 languages, `languages/`), not servers.
When the file on screen (in the editor or a read-only view) is of a
language whose server is installed, or is one of Ovra's own with a
one-command install, the status bar says "Turn on code navigation": one
press starts the server, typing the install into a terminal first when it
is missing, and the server starts once it is found; "Don't offer again"
stops the offer for that language. The choice is kept per language
(`ovra.lsp.on` in the window's storage); Stop in the status panel turns the
language off again.

With navigation on, opening a file in a trusted project starts its
language's server: diagnostics in the gutter, hover, completion, signature
help, go-to-definition (also into other files of the project), find
references, rename, quick fixes and formatting. In the read-only view,
Mod+click on a word goes to its definition and the view's menu has Go to
definition and Find references: the file opens in Edit at that word, and
the action runs once its server is connected. The status bar shows each
running server, whether it is sandboxed, and lets the person stop it. A
missing server that no one command installs shows its name and how to
install it, once per language.

Swift: sourcekit-lsp finds a Package.swift below the project root by
itself (it indexes into that package's `.build`). An Xcode project needs a
build server instead: when the root holds an `.xcworkspace` or
`.xcodeproj` and no `buildServer.json`, or one whose workspace is gone,
"Turn on code navigation" first types `xcode-build-server config` into a
terminal (installing it with Homebrew if missing; the scheme is taken to
be named as the project) and turns Swift on once the file holds
(`ui/src/lsp/swift-setup.ts`). xcode-build-server reads the flags from
Xcode's last build of the project, so files of a project never built in
Xcode still read as "No such module".

Untrusted projects get no language servers; the editor says why and links
to trust.

## Pieces

| Piece             | Where                                                           | Owns                                                                                                |
| ----------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Protocol `lsp.*`  | `crates/core/src/protocol/lsp.rs`, `ui/src/lib/protocol/lsp.ts` | the messages below                                                                                  |
| Filter            | `crates/core/src/lsp/`                                          | trust, one server per project and language, URI rewriting, answering server requests, limits        |
| `LanguageServers` | trait in `crates/core/src/services.rs`, fake in `fakes.rs`      | the seam                                                                                            |
| `ovra-lsp`        | `crates/lsp`                                                    | known servers and finding them, spawning through `Sandbox::wrap_server`, framing, process lifecycle |
| Sandbox profile   | `crates/sandbox-linux` (`wrap_server`)                          | what a server may touch                                                                             |
| Client            | `ui/src/editor/lsp/`                                            | `@codemirror/lsp-client` over Ovra's transport, a `Workspace` over the editor's buffers             |
| Status            | `ui/src/lsp/`                                                   | status-bar item, missing-server hints, stop                                                         |

## Protocol

Method and event names are `lsp.<name>`.

Requests:

- `lsp.status { project }` answers `lsp.status { trusted, sandbox, servers, known }`:
  - `trusted`: whether servers may start;
  - `sandbox`: the sandbox servers would run in, `null` for none;
  - `servers`: the project's servers (`ServerInfo`);
  - `known`: for each language Ovra knows a server for, the server's name,
    the path it was found at or `null`, and an install hint.
- `lsp.start { project, language }` answers `lsp.server(ServerInfo)`.
  Returns the running server for that project and language if there is
  one. `forbidden` for an untrusted project, `not_found` when no server is
  known or installed for the language, `unavailable` past the cap of
  running servers (4) or without the service.
- `lsp.send { server, message }` answers `ok`. `message` is one JSON-RPC
  message from the client: a request, a notification, or a response to a
  server request the core passed on (none in v1). `bad_request` for a
  message that is not JSON-RPC 2.0, names a `file://` URI, or names a path
  outside the project; `not_found` for a server that is gone.
- `lsp.stop { server }` answers `ok`; `lsp.changed` follows.

Events:

- `lsp.message { server, message }`: one JSON-RPC message from the server,
  after the filter.
- `lsp.changed { server: ServerInfo }`: a server started, stopped or failed.

`ServerInfo` is `{ id, project, language, name, state, sandbox }`, where
`state` is `starting`, `running`, `stopped` or `failed` (with `reason`
next to it), and
`sandbox` is the sandbox's name or `null` for unsandboxed.

## URIs

The UI names files `ovra:///<path>` with the path in the project, each
segment percent-encoded, and the root `ovra:///`. The client sends
`rootUri: "ovra:///"` and `workspaceFolders` with that URI.

The filter rewrites URIs only where LSP puts them, never in document text:

- values of the keys `uri`, `rootUri`, `targetUri`, `oldUri`, `newUri`,
  `scopeUri` and `baseUri`;
- the keys of a `WorkspaceEdit`'s `changes` map;
- `rootPath`, which the client never sends and the core sets to the root.

Client to server: an `ovra:` URI becomes `file://<root>/<path>` after
`RelPath::parse`; a `file:` URI anywhere in those keys is refused.
Server to client: a `file:` URI under the root becomes `ovra:///<path>`; one
outside it (a standard library, a dependency), or one with a `.`, `..` or
empty segment or a segment holding `\`, passes unchanged, and the UI shows
such a location as text it cannot open. An `ovra:` URI the server writes
passes only if it is one the UI could have written (segments that decode to
a `RelPath` with no `.`, `..`, `/` or `\`, no query or fragment); any other
becomes `about:invalid`.

## Requests from the server

The core answers them and never forwards them:

| Method                                                                                       | Answer                              |
| -------------------------------------------------------------------------------------------- | ----------------------------------- |
| `workspace/configuration`                                                                    | `null` for each item                |
| `workspace/applyEdit`                                                                        | `{ applied: false, failureReason }` |
| `window/showDocument`                                                                        | `{ success: false }`                |
| `window/showMessageRequest`                                                                  | `null`                              |
| `window/workDoneProgress/create`, `client/registerCapability`, `client/unregisterCapability` | `null`                              |
| `workspace/workspaceFolders`                                                                 | the project's root folder           |
| anything else                                                                                | error `-32601`                      |

Notifications from the server (`textDocument/publishDiagnostics`,
`window/logMessage`, `$/progress`, ...) pass through the URI filter to the
UI. v1 does not offer `workspace/didChangeWatchedFiles`: servers watch the
project themselves (reading is allowed in the sandbox), so changes an agent
makes on disk still reach them.

## Limits

- One server per project and language; at most 4 running at once.
- A message over 4 MiB ends the server (`failed`).
- The core holds back forwarding while the event channel is backed up, as
  terminals do, so a flood of diagnostics cannot make every client resync:
  while 256 events wait, or while the server messages that may still wait
  add up to 16 MiB of JSON (a stalled client cannot make Ovra hold
  hundreds of large messages).
- A server stops when the person stops it, its project loses trust or is
  removed, or it exits. It keeps running when the project closes in every
  client, so a reload does not restart it.
- Keys: F12 definition, Shift+F12 references, F2 rename, Shift+Alt+F
  format, Mod+Alt+I hover at the cursor (Mod+I edits the selection with an agent, `inline-edit.md`), Mod+. quick fix, F8 and Shift+F8 next and previous
  problem; all are in the palette under "Language:", and from the viewer
  they open the file for editing first.
- Problems: every diagnostic the project's servers published, also for
  files not open, in the Problems tab of the bottom dock ("Show problems",
  Mod+Shift+M; the status bar's "2 errors, 1 warning" opens it too),
  grouped by file, errors first. A server that stops takes its problems.
- Format on save (Settings > Editor, off by default) formats a shown file
  before it is written; no answer within 1 s or an error saves it as is.
  An action the server cannot do, and a failed request, says so in the
  editor's notice line.
- Find references (Shift+F12) lists references in files the editor does
  not show by reading up to 50 of them from disk; the server is not told
  they were opened until the person picks one.
- A rename that changes files the editor does not show writes nothing to
  disk: each such file gets the edits in its buffer as one change that
  undo takes back, and opens as an unsaved tab to review and save. Every
  file gets its edits or none does: not when one of them has unsaved
  text (the server did not see it), lies outside the project, cannot be
  edited, or the edits do not fit it, nor when more than 50 files change.
  A rename is also refused while any file of the server's language has
  unsaved text the server is not shown (it reads that file from disk).
- Quick fix (Mod+., also in the editor's context menu) asks the server for
  `textDocument/codeAction` at the selection, with the diagnostics there,
  and lists up to 20 in a menu, preferred ones first. A picked fix lands
  like a rename: unsaved edits to review, every file or none. The client
  offers `codeAction/resolve` for lazy edits; actions that are only a
  server command, or disabled, are left out, since the core refuses the
  `workspace/applyEdit` such a command would send.

## Sandbox profile

`ServerProfile { project, cache_dir, read, network }`:

- `project`: the project root, readable, never writable;
- `cache_dir`: `<data dir>/lsp/<project id>/<language>`, writable; the
  server's environment points build output there (`CARGO_TARGET_DIR`,
  `XDG_CACHE_HOME`, `TMPDIR`). Each start replaces a link or file in
  place of the cache folder or those folders with a real folder, so a
  link a server planted never sends a later start elsewhere.
  `LanguageServers::forget` deletes `<data dir>/lsp/<project id>` once
  the core stopped the project's servers because its trust was taken
  back or it was removed;
- `read`: more readable folders (toolchains the server needs);
- `network`: `Blocked` in v1 (`CARGO_NET_OFFLINE=true`).

The platform adds what `security.md` lists for agents except the agent's own
state: no `~/.claude`, no netproxy, the same hidden secrets, and the
agents' environment allowlist without the names that say where Claude
usage is billed or which cloud provider it uses. The user's package caches
(`~/.cargo/registry`, `~/.npm`, ...) are readable, never writable.

Without a sandbox a server still gets only that environment allowlist
plus `PATH` (and on Windows the names processes need there, such as
`SystemRoot`, `ComSpec`, `PATHEXT`, `TEMP` and `APPDATA`), then its own
line: `KEPT` in `crates/lsp/src/env.rs`. Ovra's tokens and keys
(`GITHUB_TOKEN`, `ANTHROPIC_API_KEY`, ...) never reach it.

On Linux (`wrap_server` in `crates/sandbox-linux`, see `security.md`) the
sandbox refuses a profile whose network is not `Blocked`, a project or
`read` folder that holds the home folder, a `read` path inside Ovra's
data folder or inside or holding a folder agents never get (`~/.config`,
`~/.ssh`, ...), `~/.claude`, `~/.claude.json` or a credentials file
(`~/.netrc`, `~/.git-credentials`, `credentials.toml`, ...), and a cache
folder inside the project or outside `<data dir>/lsp`. The server's working folder is the project.
Its seccomp filter also refuses `socket(AF_UNIX)` (`socketpair` still
works): Landlock does not limit connecting to a socket file in a folder
the sandbox shows. rust-analyzer, pyright and the vscode JSON server
were checked to make no such call (gopls and clangd not yet); `typescript-language-server` forks
`tsserver` over a `socketpair`.

## Tasks

| #   | Task                                                                                                               | Area                                     | After                |
| --- | ------------------------------------------------------------------------------------------------------------------ | ---------------------------------------- | -------------------- |
| L.0 | This spec, ADR 0007, protocol, trait and fake, `Sandbox::wrap_server`, stub `crates/lsp`, crate graph, wiring      | shared files                             | owner's approval     |
| L.F | The filter: trust, start/stop, URIs, server requests, limits                                                       | `crates/core/src/lsp/`                   | L.0                  |
| L.A | `ovra-lsp`: framing, spawn through the sandbox, lifecycle, known servers on `PATH`, a fake server binary for tests | `crates/lsp`                             | L.0                  |
| L.B | Editor client: transport, workspace, diagnostics, hover, completion, definition, rename                            | `ui/src/editor/lsp/`                     | L.0                  |
| L.C | Status bar and hints                                                                                               | `ui/src/lsp/`                            | L.0                  |
| L.D | Linux `wrap_server` profile and attack tests (`build.rs` reads `~/.ssh`, writes the project)                       | `crates/sandbox-linux`, `tests/security` | L.0, security review |
| L.E | e2e on the fake server: diagnostics appear, go-to-definition opens the file                                        | `tests/e2e`                              | L.A, L.B, L.F        |
