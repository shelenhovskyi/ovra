# Extensions

Status: approved by the owner 2026-12-05 (spec, ADR 0031 and the new
crate `ovra-ext-host`). The owner approved the model on 2026-12-01
(four levels, screens bound to a file type, formatters and linters as
commands, background extensions; no VS Code extension compatibility):
section 10 of `redesign-board.md` and the research
`extensions-vscode-top20.html` in the project's shared files. This spec
places that model in the list window (concept C, `redesign-list.md`) and
the Paper style. Decision: ADR 0031.

## Why

Most popular editor extensions are thin wrappers over a language server, a
command line tool or an AI. Ovra already takes language servers (ADR 0007),
MCP servers (`project-mcp.md`) and agent plugins (`plugins.md`) directly.
What is missing: formatters and linters that are commands (Prettier, black,
ruff), languages Ovra's table does not know, screens for files that are not
text (`.ipynb`, `.csv`, `.excalidraw`, `.drawio`), and small helpers that
react to Ovra's events (time tracking, a message to a chat when a task
ends). An extension gives Ovra data; Ovra draws it and runs what it names
in the sandbox, or, where there is none, only as the person chose.

## What an extension is

A folder with `ovra-extension.json` at its top. Nothing else is required.

```json
{
  "id": "acme.csv-table",
  "name": "CSV table",
  "version": "1.2.0",
  "description": "Shows .csv and .tsv files as a table.",
  "languages": [],
  "formatters": [],
  "linters": [],
  "viewers": [],
  "commands": [],
  "settings": [],
  "background": null
}
```

- `id`: `publisher.name`, each `[a-z0-9-]{1,40}`. Ovra's own use the
  `ovra.` publisher, which a person's extension cannot take.
- Every path in the manifest is relative, stays inside the folder after
  resolution and names no symlink. Limits: 256 KiB manifest, 2,000 files,
  50 MiB per extension; 32 entries in each list.
- Unknown keys are refused at every level, and so are duplicate keys, so
  a later field is never silently dropped by an older Ovra. Strings have
  length caps; `name`, `title` and `description` refuse control and bidi
  characters; an id part cannot be a Windows reserved name (`con`, `aux`,
  `nul`, `com1`...), and a name cannot start with "Ovra".
- What an extension may do is read from what it brings. There is no
  separate permission list that could say less than the manifest does.
  The sentences the person reads are built only from the structured
  fields and name every command line exactly (program and arguments);
  the extension's own `description` is shown apart from them.

## The four levels and the background

| Level                  | Brings                                                                  | Runs                                                                                                            | Where the person sees it                                                                          |
| ---------------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| 1. Agent side          | skills, commands, subagents, hooks, MCP servers                         | through the agent                                                                                               | Claude plugins (`plugins.md`) and the project's MCP servers. Ovra extensions bring none of these. |
| 2. Languages and tools | `languages` (a language server for file names), `formatters`, `linters` | programs found on `PATH`, never shipped; an extension's in the sandbox, without one only by the person's choice | Side > Files: diagnostics in the editor, "Format file" in the palette, format on save             |
| 3. Inserts             | `commands` (palette entries), `settings` (a form Ovra draws)            | a program in a new terminal, no shell, its line shown before the press                                          | the palette; Settings > Extras > Extensions > the extension                                       |
| 4. Own screen          | `viewers` bound to file names                                           | the extension's HTML and JavaScript in its own isolated webview                                                 | Side > Files, in place of the text editor for that file                                           |
| Background             | `background`: events it wants and hosts it may reach                    | the extension's own command, in the sandbox, without one only by the person's choice                            | nowhere on screen; a line in Activity when it fails, and in Access > What leaves this computer    |

### Level 2: languages and tools

```json
"languages": [{
  "language": "zig", "files": ["*.zig", "*.zon"],
  "server": { "program": "zls", "args": [], "install": "brew install zls" }
}],
"formatters": [{
  "name": "Prettier", "files": ["*.ts", "*.tsx", "*.css", "*.md"],
  "program": "prettier", "args": ["--stdin-filepath", "${file}"],
  "install": "npm install -g prettier"
}],
"linters": [{
  "name": "Ruff", "files": ["*.py"],
  "program": "ruff",
  "args": ["check", "--output-format", "sarif", "--stdin-filename", "${file}", "-"],
  "output": "sarif", "install": "pipx install ruff"
}]
```

- `program` is a bare name, resolved to an absolute path from the
  absolute entries of `PATH` only (never the project or the current
  folder). An absolute path, a path into the extension's folder or a shell
  line is refused: level 2 describes tools the person installed and ships
  no files of its own. On Windows a `.bat` or `.cmd` target is refused
  (arguments would pass through `cmd.exe`), except a shim npm or pnpm
  made (Prettier's `prettier.cmd`): Ovra reads the script it names and
  runs Node with that script instead, never `cmd.exe`.
- `install` is text shown to the person and never run.
- A formatter's sentence says it can change the text: "Can change the
  text of .ts files when you save" (with format on save, its output is
  saved unseen). Secret-looking names are one shared list in code
  (`.env*`, `id_rsa`, `*.pem`, `*.key`, `credentials.json`, ...).
- `${file}` is the file's absolute path, so it never starts with `-`; it
  is the only placeholder. Arguments are passed as a list, never through a
  shell, and refuse control and bidi characters.
- Formatters and linters read the file's text on stdin. A formatter's
  stdout becomes one edit in the editor (undo takes it back); it never
  writes a file itself. A linter's stdout is parsed as SARIF 2.1 (`results`
  with `ruleId`, `level`, `message.text`, one `physicalLocation` region) or
  as `lines` (`file:line:column: severity: message`, one per line) and
  shown as the editor's diagnostics beside the language server's. Only
  diagnostics for the opened file are kept, and parsing stops at the
  output cap.
- They run as language servers do (ADR 0007): only for a trusted project,
  from the person's action (opening, saving, "Format file"), through the
  sandbox with `ServerProfile` (project read-only, a cache folder per
  project, extension id and entry index, network off). The project's
  secret files (the shared list above, also through links, every git
  `config` and the task copies) are hidden from them (`ServerProfile::hide`): their
  output can be saved into a file unseen, so what they could read could
  leave in a commit. A project too large to look through (over 200,000
  entries outside `node_modules` and build output) runs none of them. An
  extension's language server is looked through when it starts, so a
  secret file made later stays readable to it until it starts again. A bare name on
  `PATH` is still any program (`node -e ...`), so **language servers,
  formatters and linters an extension names run through the sandbox
  whenever there is one.** Where there is none (a Mac with the sandbox
  off, Linux without bubblewrap), they run only when the person turned
  on "Run without the sandbox" on the extension's page or at Add (owner,
  2026-12-05). The switch shows only then, with its risk at that moment:
  "Its programs run with your rights: they can read and change your
  files, .env included, and use the network. Or turn on the sandbox in
  Access." Without a sandbox nothing can hide the secret files above, so
  an unsandboxed run carries no `hide` (only the sandbox path builds a
  profile, and the unsandboxed fallback still refuses one with files to
  hide). It is off by default, kept per extension, and cleared by an update that
  brings more (see Update). Turning it off stops the extension's
  unsandboxed language servers. Without it, "Format file" says "<name>
  runs only with the sandbox or with Run without the sandbox on" and its
  linters add nothing. The built-in `ovra.languages`, which Ovra
  reviews, needs no choice: its language servers keep ADR 0007's
  unsandboxed fallback, and its formatters and linters run unsandboxed
  in the same way. Unsandboxed runs keep every other rule: a trusted
  project, a bare name on the absolute entries of `PATH`, no `.bat` or
  `.cmd`, the text on stdin, the project as the working folder, stderr
  dropped, and the environment of an unsandboxed server (only the
  sandbox's list of names, caches and temporary files in the entry's
  cache folder). The core allows each unsandboxed run explicitly;
  `crates/lsp` refuses one it did not. A run is cut off after 5 s
  (formatter) or 15 s (linter); output over 4 MiB is dropped.
- Ovra's own table (`crates/lsp/src/known.rs`) becomes the built-in
  extension `ovra.languages` in the same format, plus formatters and
  linters for the common languages. A language server an extension names
  for a language Ovra already serves comes after Ovra's in the search
  order; the person can pick it on the extension's page.
- Format on save (Settings > Editor) uses the language server's formatting
  when it has one, else the first formatter that matches the file. The
  timeout and "save anyway" rule of `editor/lsp/format.ts` hold for both.

### Level 3: inserts drawn by Ovra

```json
"commands": [{ "title": "Build with CMake", "run": { "program": "cmake", "args": ["--build", "build"] } }],
"settings": [{ "key": "tabSize", "title": "Spaces per tab", "type": "number", "default": 2 }]
```

- A command is a palette entry, titled with the extension's name first
  ("CSV table: Build"), that shows its exact line. Pressing it
  opens a new terminal in the side that runs `program` with `args`
  directly, as a list and with no shell, in the project's folder; the
  terminal's title shows the line. Nothing is typed into an existing
  shell. Same rules as level 2 for `program` and arguments. No other
  trigger runs it (no keys of its own, no events).
- Terminals are never sandboxed (`security.md`), so a level 3 command
  runs with the person's full rights, as anything they start in a
  terminal does. Its install sentence says so and names the line.
- Settings are a form on the extension's page: `text`, `number`, `switch`,
  `choice`. Values are kept per extension in Ovra's data folder and given
  to its viewers and background command. No secret fields in v1 (keys go
  through the secrets work, `secrets.md`, with the owner).
- Level 3 has no CSS, no icons and no words of its own on Ovra's screens
  besides the titles above. An Activity line for a background
  extension that failed is the only other insert.

### Level 4: screens for a file type

```json
"viewers": [{ "title": "Table", "files": ["*.csv", "*.tsv"], "entry": "view/index.html", "writes": true }]
```

- `files` is `*.<ext>` or an exact base name: no `/`, no `**`, no bare
  `*`. Names on the protected list (`crates/core/src/protected.rs`) and
  secret-looking names (`.env*`, keys, `.mcp.json`, `.claude/`,
  workflow files) are refused for viewers.
- Opening a matching file in Side > Files shows the extension's screen
  instead of the text editor. The file header gets one segmented control
  "Table | Text" (the viewer's title); the choice is kept per file type.
  Nothing else on screen changes.
- **The screen's own webview.** A screen runs in a separate child webview
  of the app window (label `ext-screen-<n>`), laid exactly over the
  editor's area, never in a frame inside Ovra's page: WebKit has no site
  isolation, so a frame would share the process that holds Ovra's IPC.
  The child webview has its own non-persistent data store (WKWebView
  `nonPersistent`, on Windows its own WebView2 environment
  (a user data folder of its own, `<data>/webview/ext-screens/`, emptied
  at start, and InPrivate), a WebKitGTK
  ephemeral context), so it is a separate web process with no storage
  or cookies that outlive it. Capabilities are scoped by webview, not
  window: `main.json` becomes `"webviews": ["main"]` and `remote.json`
  `"webviews": ["ssh-*"]` (no `windows` key in any capability), and a new
  capability `ext-screen.json` has `"webviews": ["ext-screen-*"]` and
  grants only the bridge commands. The bridge commands are added to the
  command list in `app/build.rs`, so an unlisted command cannot be allowed
  by default. Every app command takes the calling `tauri::Webview` and
  checks its label; `ovra_call` and `ovra_subscribe` refuse any label
  other than `main` and `ssh-*`. Tauri's invoke key is not relied on. The
  capability change lands first, in its own security commit.
- The screen's webview loads only its extension's served path and is
  closed when the file closes, the person leaves the tab, or the
  extension is turned off.
- **The served path.** The app's custom protocol (`ovra-ext://localhost/<id>/`,
  on Windows `http://ovra-ext.localhost/<id>/`), one path per extension,
  ending in `/`. Every response under it, also 404s and errors, carries
  `Content-Security-Policy: default-src 'none'; script-src <its path>;
  style-src <its path> 'unsafe-inline'; img-src <its path> data: blob:;
  font-src <its path>; connect-src 'none'; form-action 'none'; frame-src
  'none'; frame-ancestors 'none'`, `Referrer-Policy: no-referrer`,
  `X-DNS-Prefetch-Control: off`, `X-Content-Type-Options: nosniff` and a
  MIME type from a fixed table. It never redirects, never lists a folder,
  never falls back to an index, and returns only files of that
  extension's folder: paths go through `RelPath::parse` (no `..`, percent
  tricks, `\`, NTFS streams or short names) and symlinks are refused when
  serving, not only at Add. Settings and file text are never served; they
  go through the bridge. The protocol serves `<id>/` only to an
  `ext-screen-*` webview opened for that extension
  (`UriSchemeContext::webview_label()`). A navigation of the screen's
  webview to any other URL is cancelled (`on_navigation`, comparing the
  parsed scheme, host and path prefix; `blob:`, `data:` and `about:`
  refused). Downloads are refused (`on_download` returns false, as
  `app/src/preview.rs` does), new windows through `on_new_window`
  returning `Deny`, and every permission request (camera, microphone,
  location, notifications, clipboard read, MIDI) is denied in each
  engine's handler. Responses also carry `Permissions-Policy: camera=(),
  microphone=(), geolocation=(), clipboard-read=(), display-capture=(),
  usb=(), serial=(), hid=(), midi=()`.
- **Network.** None: `connect-src 'none'`, navigation pinned, and per
  engine the screen webview's WebRTC and direct lookups are cut:
  WebKitGTK with `enable-webrtc` false (asserted at start) and the
  screen's ephemeral context's network proxy set to a refusing proxy; WebView2 with
  the screen's own environment started with
  `--force-webrtc-ip-handling-policy=disable_non_proxied_udp` and a proxy
  that refuses every connection; WKWebView with the screen's own data
  store and its `proxyConfigurations` set to a refusing proxy (macOS
  14+). Step E3a checks each engine first (and that the bridge works with
  `connect-src 'none'`). Screens are offered only where, at start, each
  switch was applied and checked (WebKitGTK cannot read its proxy back:
  a probe webview built as every screen is fetches a listener of Ovra's
  on loopback, and the request must never arrive; the WebView2
  environment created with its arguments and proxy, read back; macOS 14
  or later with the proxy set) and the engine is at least the version
  E3's tests passed on (WebKitGTK 2.52 or later); otherwise files open as
  Text and the extension's page says so.
- **The bridge.** Tauri commands granted to the screen's label only:
  `ext_ready` (Ovra answers once per webview with `{file: {path, text},
  theme, settings}`), `ext_changed(text)` (a string, and only when
  `writes` is true; Ovra marks the file unsaved, and the person's save
  writes it with local history and undo as the editor does),
  and `ext_open(link)`. The core ties each
  webview to the one file it was opened for; no command takes a path.
  Nothing from the screen is rendered as HTML. Messages over 16 MiB are
  dropped; past 20 a second, only the latest `ext_changed` text is kept,
  so an edit is never lost.
- **Links.** `ext_open(link)` is parsed as a URL: `https:` only, no
  userinfo, no control or bidi characters, at most 2,000 characters. Ovra
  shows the host (in punycode) and opens it through `open.url` only after
  the person presses it; one link waits at a time.
- `theme` is Ovra's colour and type tokens, so a screen can look like
  Ovra; inside its webview it may use its own CSS.
- **App only in v1.** In an ordinary browser Ovra cannot give a screen its
  own process or cut WebRTC, so headless mode, remote windows (ADR 0016)
  and the phone (ADR 0014) show no screens: files open as text and the
  extension's page says "Screens work in the Ovra app". The daemon has no
  route for extension files. Ovra's own page CSP is unchanged.
- If Ovra restarted while a screen was opening, that file opens as Text
  next time.

### Background extensions

```json
"background": {
  "events": ["file.saved", "task.ended"],
  "run": { "entry": "bin/heartbeat.js", "interpreter": "node" },
  "hosts": ["api.wakatime.com"]
}
```

- The only level that runs the extension's own code as a process. It runs
  **in the sandbox** whenever there is one. Where there is none (a Mac
  with the sandbox off, Linux without bubblewrap) it runs only with the
  same per-extension "Run without the sandbox" as level 2, and the risk
  said at that switch is wider: "Its program runs with your rights: it
  can read and change your files, .env included, and reach any site." Without a sandbox
  the profile below, the cleared home and the `hosts` limit cannot be
  enforced; the cleared environment, the events and the cut-off still
  apply. Without the choice, nothing runs. Where the sandbox is on but
  cannot hold a background run (macOS, Windows for now), the person's
  per-extension choice applies as where there is none, and the page says
  why instead of pointing to the sandbox switch. Everywhere the sandbox
  can hold it, it is always used, whatever the choice.
- Profile: readable are the extension's folder, the interpreter's
  install folders (bound back where they sit in a hidden folder) and the
  system read-only, without homes, `/root`, `/srv`, `/opt`, mail, spool,
  logs, `/tmp`, `/run`, `/mnt`, `/media`, projects and Ovra's data;
  writable is its own data folder; nothing of any project (an event says
  what it needs). The network goes through its own netproxy
  with exactly the `hosts` it named: DNS names, port 443 only, no
  wildcards, checked against resolved addresses (no loopback, no private
  addresses) as agents' proxies are, and only after the person accepted
  those hosts on install. That netproxy injects no secrets.
  `interpreter` is a bare name resolved as level 2's `program` (`node`,
  `python3`, `deno`, `bun`); `entry` is inside the folder. "The
  interpreter's install folders" is the folder above the `bin` folder that
  holds the resolved real binary, or the binary's own folder when that is
  not `bin`. It is refused when it is `/`, the home folder or any folder
  above it, inside a project, inside Ovra's data folder, or holds any path
  of `KEYS_IN_HOME` or `AGENT_STATE_IN_HOME` (`crates/core/src/protected.rs`);
  `/opt/homebrew` and `/usr/local` are taken whole when they hold no home
  path. Its data folder is outside
  `<data>/extensions/<id>/`, so its writes never change the checked hash.
- The environment is cleared to a fixed list: `PATH` (absolute entries),
  `HOME` set to its data folder, `TMPDIR` (`TEMP`, `TMP` on Windows) to a
  folder in it, `LANG`, and the proxy variables.
  `ANTHROPIC_API_KEY`, `GH_TOKEN` and the like never reach it.
- Events (v1): `file.saved` (the project's name and the saved file's
  path in it), `task.started` and `task.ended` (the project's name, the
  task's title, how it ended: `done` after each finished turn of the
  task's lead with no part still working, so one task can send it more
  than once). Events from untrusted projects and from
  task copies are never sent. The install sentences say what is sent and
  where ("Sends the project's name and the saved file's path to
  api.wakatime.com when you save a file"). One JSON event on
  stdin per run; at most one run at a time per extension, events in
  between are folded into the next run's list; cut off after 10 s. The
  cut-off covers what is still running when the command is cut off;
  without the sandbox, children a command leaves after it exits on its own
  are not tracked. Output
  is ignored; a failure writes one Activity line under the extension and
  turns it off after five failures in a row.
- Access > What leaves this computer lists each background extension with
  its hosts and events.

### Agent tools, log sources and a side tab

Owner 2026-12-06 (items 39 and 34–38 of the agent tools page): an
extension may give agents tools, give the Logs tab a source and give
the side panel a tab, so Firebase, Docker, databases, game engines and
notebooks become extensions instead of Ovra code.

```json
"agent_tools": [
  {
    "name": "emulator_logs",
    "description": "Reads the last lines of the Firebase emulators' log.",
    "run": { "program": "tail", "args": ["-n", "${lines}", "firebase-debug.log"] },
    "inputs": [{ "name": "lines", "description": "How many lines", "type": "number", "default": "200" }],
    "reads": true
  }
],
"agent_server": { "program": "python3", "args": ["${ext}/kernel_mcp.py"] },
"log_sources": [
  { "name": "Emulators", "run": { "program": "firebase", "args": ["emulators:start"] } }
],
"side_tab": { "title": "Firebase", "entry": "tab.html" }
```

- **`agent_tools`** reach agents as the MCP server `ext_<publisher>_<name>`
  (the id with `_` for the dot), so a tool reads
  `mcp__ext_acme_firebase__emulator_logs`. Ovra answers that server
  itself; `tools.json` does not change. A tool runs its program with its
  arguments, no shell, in the caller's working folder, as the caller's
  own commands run: in the sandbox where they run in it, with the
  person's rights where they do not, and then never a line the person's
  own Claude settings deny. Every sandbox hides Ovra's data, so a tool
  whose line names `${ext}` refuses to run in one (a later sandbox grant
  may read that one folder). `${<input>}` is the only placeholder
  and stands for a whole argument; `${ext}` names the extension's folder.
  An input value is at most 1,000 bytes, holds no control or invisible
  character and cannot start with `-`. Output: stdout and stderr, at most
  64 KiB, cut off after 120 s, wrapped as untrusted text like
  `server_logs`. Names are `[a-z][a-z0-9_]` up to 40, descriptions one
  line up to 120 characters; tools load per extension and on demand
  (Claude's tool search), never all at start.
- A tool with `"reads": true` runs without asking at every level: the
  person allowed exactly that line when they allowed the extension.
  Others are decided like any MCP tool by the task's access (asked,
  Always allow per tool or per extension).
- **`agent_server`**: the extension's own MCP server (stdio), passed to
  each agent's session under `ext_<publisher>_<name>_mcp`; its tools are
  decided like any other MCP server's. It starts with the agent's rights.
- Agent tools and servers reach only workers and a task's own agent in a
  trusted project where the extension is on; never a coordinator or a
  research session. A project's own MCP server cannot take a name that
  starts with `ext_`.
- **`log_sources`**: a command whose output is a source in the side
  Logs tab (`docs/specs/logs.md`, stream S3); the person starts and
  stops it there, it runs with the person's rights in the project's
  folder like a palette command, and agents read it with the Logs tools.
  Until the Logs tab lands, `ext.log_sources` only lists them.
- **`side_tab`**: a screen (level 4 rules, its own webview, served path
  and CSP) shown as a side panel tab with the extension's title. It
  opens no file: its bridge has no file. Like every screen it works
  only where screens are offered.
- Sentences: "Gives agents the tool "emulator_logs". It runs `tail -n
  <lines> firebase-debug.log` in the task's folder without asking." (or
  "when the task's access allows it"); "Gives agents the tools of the
  MCP server `python3 <extension>/kernel_mcp.py`, which runs with the
  agent's rights."; "Adds "Emulators" to Logs. It runs `firebase
  emulators:start` in the project's folder when you start it."; "Adds the
  side tab "Firebase". It sees no file."
- Reach: a new tool, server, source or tab; any change to a program,
  argument, input or a tool's description (agents read it as the tool's
  own words); `reads` turned on; a changed tab entry.
- **Python tools** (`docs/specs/ext-python-tools.md`): a tool may name
  `"python": "tools/x.py"` instead of `run`. Its script runs in the code
  mode worker and reaches only the functions its `uses` names
  (`read_files`, `logs`, `settings`, and `http` with the tool's own
  `hosts`, fetched through the netproxy). One that fetches nothing runs
  without asking, a draft's too; its `.py` file changing is not reach.

## Install, update, remove

- **Settings > Extras > Extensions** (a page inside Extras; no new group).
  One row per extension: its name, one line of what it brings ("Formats
  .ts, .css. Shows .csv files"), a switch. The row opens the extension's
  page: what it does in sentences built from the manifest, its settings,
  "Off in this project", Remove.
- **Add from folder…** picks a folder (the system dialog, or Ovra's folder
  browser in headless mode). Ovra reads the manifest, shows the sentences
  ("Shows .csv files you open. It sees only that file." / "Sends data to
  api.wakatime.com when you save a file."), and Add copies the folder into
  `<data>/extensions/<id>/`. That press is the consent; there is no second
  dialog. Nothing is downloaded and no install script runs. Without a
  sandbox, an extension that brings programs (level 2 or background)
  shows "Run without the sandbox" under its sentences, off; turned on
  there, it is set with the Add.
- **Copying** goes into a staging folder, never follows a symlink
  anywhere in the tree, refuses FIFOs and devices, counts the limits while
  it copies, then renames into place in one step. Ovra records a hash of
  the manifest and of every file. Before serving or running anything it
  checks that hash; a folder that changed, or one Ovra never added, stays
  off until the person presses Add again. `<data>/extensions` is
  read-only or hidden in every sandbox profile (agents, pods, servers,
  formatters, background runs).
- **Update** = Add from folder with the same id. If any field other than
  `name`, `version` and `description` differs from the accepted manifest
  in a way that adds reach (computed from the parsed form, with a test per
  field: a changed `program` or argument (level 2, level 3 and language
  servers), a wider `files`, a new entry of any list, a
  new host or event, a changed `interpreter` or `entry`, a viewer that now
  writes), the new sentences are shown and the press is needed again,
  and "Run without the sandbox" is cleared and asked again with them;
  otherwise it replaces with one line "Replaces CSV table 1.2.0 with
  1.3.0" and keeps the choice.
- **Remove** acts at once: background runs, its language servers and
  running formatters or linters stop, and its screens close. The switch
  turned off, "Off in this project" (in that project), a failed hash
  check and a project losing trust do the same.
  An Undo line follows ("CSV table removed · Undo"); the folder goes to
  `<data>/extensions/.removed/` until the next start. When that folder
  is purged the removal is final and its data folder
  `<data>/ext-data/<id>/` goes too, so a later extension with the same id
  inherits no tokens.
- **Per project:** on in every trusted project, with "Off in this project"
  on its page. Levels 2 and 3 and the background need a trusted project;
  a screen (level 4) works in any project, since it sees only the opened
  file.
- Agents never install or turn on extensions, and change only their own
  draft ("Live extensions" below); `tools.json` gets `ext_check`,
  `ext_try` and `ext_logs` for workers.
- Remote windows (ADR 0016), the phone (ADR 0014) and headless mode show
  no extension screens in v1. Settings values are the extension's data:
  they never reach the sentences shown at Add.

## Rules from the owner's principles

- An extension adds no place but its own `side_tab` (owner 2026-12-06):
  no top-bar item, no list group, no Settings group, no badge or count.
  Anything it needs from the person goes to the one Needs you list.
- No marketplace, no downloads, no VS Code or Open VSX extensions, no
  themes, no UI translations, no inline AI completion.
- Ovra never shows "Extensions" anywhere until one is added, besides its
  page in Extras.

## Live extensions: made by an agent

Owner 2026-12-06 (items 34–38). The person describes what they want; an
agent builds and tests the extension; it works without restarting Ovra.

- **Create extension…** sits on the Extensions page, in the palette and
  in the Terminal's menu on a command line ("Create extension for
  `firebase`…"). It opens the new-task box with the "Extension maker"
  template: what the manifest holds, the levels, examples, and the
  person's words. The task is an ordinary task in the open project.
- **The draft** is the folder `.ovra/extensions/<id>/` in the task's
  copy. The agent may write only there for extensions: Ovra's
  extensions folder stays out of every agent's reach, and an accepted
  extension's files never change under it. This is the one loosening of
  "agents cannot change extensions": an agent changes its own draft.
  `.ovra` stays read-only in every sandbox except
  `.ovra/extensions/` in a worker's own task copy (owner, 2026-12-06):
  bubblewrap mounts it writable over the read-only `.ovra`, Seatbelt
  allows writes under it, the Windows sandbox grants Modify on it. Names
  protected anywhere (`CLAUDE.md`, `.claude`, `.git`, ...) stay
  read-only inside it. Without the sandbox, Full access and Auto let
  the file tools (Write, Edit) change the same files there unasked; a
  shell command there and the rest of `.ovra` still ask. The
  project's own folder, a direct session and a research session get no
  such folder; a missing one is made, one that is a link is refused.
- `ext_check {folder}` runs the manifest checks of Add and answers the
  sentences the person will read. Nothing runs.
- `ext_try {folder, tool?, command?, input?}` first makes the draft live:
  the person gets one card in the task ("<Name> (draft) wants to: …" with
  the sentences, Allow / Deny; never Always allow, and no access level
  or saved rule answers it), never from the phone. After Allow the
  draft is on for that task's project: its tools, commands and sources
  work at once. Then `ext_try` runs the tool or palette command the way
  the person would (output back to the agent, 120 s, 64 KiB).
- **Live reload**: Ovra reads a live draft from its folder at each use
  and hashes it. A change that adds no reach is taken at once (the
  palette, tools and tab pick it up; a tab reloads). A change that adds
  reach turns the draft off and the next `ext_try` asks with a card that
  holds only the new sentences.
- A draft's files keep changing under it, so its agent tools reach only
  the session that made it (through `ext_try`), and a `reads` tool of a
  draft asks by the task's access like any command. It is read only
  inside that session's folder with no link on the way. A draft that
  the person turned off in the project, or that brings more than they
  allowed, asks again. Until `ext_event` and `ext_screen`, a draft may
  not bring `background`, `viewers`, `side_tab` or `log_sources`.
- `ext_logs {folder}` gives the agent the end of the draft's own runs
  (tools, commands, sources). `ext_event {folder, name}` and
  `ext_screen {folder}` follow with background and screen drafts.
- **Where it lives**: "In this project" (the default for a task: the
  draft is kept with the task's changes, in `.ovra/extensions/<id>/`)
  or "For me" (Add from that folder copies it into
  `<data>/extensions/<id>/`, seen in every project). Anybody who opens a
  project with `.ovra/extensions/` sees "This project brings Firebase ·
  Add" on the Extensions page; nothing in it runs until they press Add.
- **The page** of a live draft shows Draft, Edit with agent (a new task
  with the folder as context), Open folder, Keep for me. A kept version
  stays in `<data>/extensions/.versions/<id>/` for Undo of the next
  update.
- Agents still never press Add or Allow, turn an extension on, or change
  one the person added.

## Code

- `crates/core/src/ext/`: manifest parsing and checks (pure), sentences,
  the event fold, `protocol/ext.rs` (`ext.list`, `ext.inspect`,
  `ext.add`, `ext.remove`, `ext.undo_remove`, `ext.set`,
  `ext.set_unsandboxed`, `ext.set_setting`, `ext.commands`, `ext.run`,
  `ext.format`, `ext.lint`; event `ext.changed`) and its `.ts` twin.
- Trait `Extensions` in `services.rs` (folder copy, listing and
  storage only), fake in `fakes.rs`, real one in a new crate
  `crates/ext-host` (`ovra-ext-host`, depends on `ovra-core` only), wired
  by `daemon` and `app`. Formatters, linters and extension language
  servers are run by `LanguageServers` in `crates/lsp`
  (`LanguageServers::run_tool`, and extra server definitions from the
  core): they reuse its server sandbox profile, its cache folders under
  `<data>/lsp/<project>/` and its `forget` (with `forget_ext` when an
  extension is removed). The new crate adds an edge to
  `scripts/crate-graph.json` (architecture: the owner approves it with
  this spec and ADR 0031).
- `services.rs` gains a netproxy start with no base list (port 443 only,
  CONNECT only, no secrets: `NetProxy::start_hosts`) and a `Sandbox`
  profile for background runs (no project: `Sandbox::wrap_ext` with
  `ExtProfile`). They land first as their own hot-spot task (security
  code), before E5.
- Background runs (E5): the core keeps the events, the fold and the
  failure count (`crates/core/src/ext/background.rs`), starts each run's
  netproxy and writes the Activity line; `LanguageServers::run_background`
  in `crates/lsp` runs the command, reusing its `PATH` search, its batch
  file rule and its process handling. Its data folder is
  `<data>/ext-data/<id>/`. Only the Linux sandbox holds a background run
  so far (`Sandbox::wraps_ext`); on macOS and Windows a background
  command runs only by "Run without the sandbox", with their sandbox on
  or off, until their sandboxes gain the profile.
- UI: `ui/src/extensions/` (the page, and the placeholder that tells the
  app where to lay a screen's webview);
  `viewers/kind.ts` asks the registry before its own table; palette
  entries come from `palette/sources.ts`.
- Screens: `app` only, a custom protocol serving `<data>/extensions/<id>/`
  with the policy above, the child webviews (Tauri's multi-webview API,
  `Window::add_child`, behind its `unstable` feature that `app/Cargo.toml`
  turns on; covered by the upgrade re-test),
  their capability and the bridge commands; the daemon serves no
  extension files in v1. The core keeps which file each screen webview
  was opened for.

## Steps

Each step lands on `main` with tests and goes past the reviewer agent
(security code: manifest checks, screen webview, capability, bridge, CSP, sandbox profiles,
netproxy).

| Id  | What                                     | Done when                                                                                                                                                           | Size |
| --- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| E1  | Manifest, list, add, remove, per project | `ext.*` list/add/remove/set; `ovra-ext-host` stub then real; Settings > Extras > Extensions page with sentences; nothing runs                                       | M x2 |
| E2  | Level 2                                  | `ovra.languages` built in; extension language servers; formatters and linters as commands through the sandbox; "Format file"; format on save picks LSP or formatter | M x2 |
| E3a | Per-engine spike                         | which switch cuts WebRTC and lookups in each child webview; Tauri multi-webview with its own data store and capability on 3 OSes                                    | S    |
| E3  | Level 4                                  | protocol, served path and policy, child webview and capability, bridge, "Table \| Text"; example `examples/extensions/csv-table`; security tests below on 3 OSes    | M x3 |
| E4  | Level 3                                  | palette commands into the terminal; settings form                                                                                                                   | S    |
| E5  | Background                               | events, runs in the sandbox (or by "Run without the sandbox"), per-extension netproxy, Activity line, What leaves this computer                                     | M    |

Not in v1, each its own later spec: a debugger (first an agent tool over
DAP, then a small screen), notebook kernels (a `.ipynb` screen shows and
edits cells and saved outputs; running them needs a long-lived sandboxed
process), screens not bound to a file, extensions a project ships in its
repository, secret settings, a catalog.

## Tests

- Core: manifest fixtures (good, each refusal) with `insta` snapshots of
  the parsed form and sentences; event folding with a fake clock;
  formatter and linter output parsing (SARIF, lines) on fixtures.
- `ext-host`: add/replace/remove on a temp folder; symlink and size
  refusals; formatter run through the fake sandbox.
- UI: the page, the switch, Undo; the placeholder reports the editor
  area's bounds; `viewers/kind.ts` picks the screen.
- Core: each screen webview is tied to one file. `app`: bridge commands
  refuse a label they did not open and a viewer that does not write.
- e2e (one spec, inside the budget): add the example from a folder, see
  its page; in headless mode a `.csv` opens as text and the page says
  screens work in the app. The table itself is tested in the app's real
  webview with the security tests.
- Security tests (`tests/security`): a hostile example screen, loaded
  by a test build of the app (a `security-test` feature that opens the
  example and quits; no WebDriver), tries `fetch`, the Tauri IPC with
  every other command, including `ovra_call` with a valid frame and
  `ovra_subscribe`, and the bridge with a forged file, `ext_changed`
  on a viewer that does not write, navigation to `http://localhost:<port>`
  and to another extension's path, `window.open`, `<a download>`,
  `getUserMedia`, `navigator.geolocation`,
  `Notification.requestPermission`, `document.referrer`,
  `RTCPeerConnection` with STUN and TURN servers, `<link
  rel=dns-prefetch|preconnect|prefetch|prerender>`, `<a ping>`,
  `window.webkit.messageHandlers.*.postMessage` and
  `chrome.webview.postMessage` with a forged payload; local UDP and TCP
  listeners and a test resolver outside the webview receive nothing, no
  command runs, and the screen still loads its own script and image, on
  all three OSes, and again on every Tauri or wry upgrade. The
  `security-test` feature changes no capability, CSP or webview setting
  and is never in release builds. Each manifest
  field that adds reach has an update test.
