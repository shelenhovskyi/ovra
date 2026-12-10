# MCP Apps: a tool server's own screen in the task

Status: approved by the owner 2026-12-10 18:16 UTC ("yes, as in the spec"),
reviewer pass 1 taken in. The owner took this
item ("MCP Apps", `modern-features-2026-12-10`, item 5), which is their
yes to third-party code drawn in Ovra's window. ADR 0041.

## Why

MCP Apps (extension `io.modelcontextprotocol/ui`, stable spec 2026-01-26)
lets an MCP server give a tool its own small screen: a chart, a form, a
board. Claude, ChatGPT and VS Code show them. `claude -p` does not, and it
keeps what Ovra would need to show one: the tool's `_meta.ui`, the
result's `structuredContent`, and a connection the screen can call the
server back through. Today an Ovra agent that calls such a tool shows only
its text.

## What the person sees

- A finished tool call whose tool has a screen (`_meta.ui.resourceUri`)
  shows the screen under its row in the task conversation, framed, as wide
  as the reading column. Its height follows the screen
  (`ui/notifications/size-changed`), at most 640 px; it scrolls inside past
  that. A call that was denied or stopped shows no screen.
- The frame's head names the server ("From docs") with two quiet
  buttons: **Reload** and **Hide screen** (the row keeps the plain result,
  as today; **Show screen** brings it back). Nothing else stands around
  it. A frame that loads a second page (the screen navigated away) is
  removed: "The screen left its page", until Reload. That is cleanup, not
  containment (a page that leaves before its own load slips past it):
  the window's `frame-src` (loopback only) and the bridge's origin check
  are what hold a screen.
- **Where the agent's network is limited** (a sandbox with the netproxy),
  a screen could talk past that limit, so it does not run by itself: the
  row shows the text and one button, **Show screen**, whose tooltip says
  "Its page can reach the internet past this task's network limits."
  The press shows every screen of that server in that task. Where the
  agent reaches the web itself (no sandbox, Full access, open network),
  screens show at once: they reach nothing the agent could not.
- Only the last 3 screens of a conversation run; older ones fold to
  **Show screen** (one press), so a long conversation stays light.
- When the screen sends a message (`ui/message`) right after a click in
  it (the frame holds focus and the click's user activation is still
  live; a web view without `navigator.userActivation` never counts one,
  so there such messages and links do nothing), its text (at most 4 KB) goes into that task's reply box as a draft,
  "From docs: ...", if the box is empty; the person sends it or not. A
  screen never speaks as the person and never touches what they typed.
- A link the screen opens (`ui/open-link`) right after a click in it opens
  in the person's browser, `https:` only.
- A tool call the screen makes asks with the task's approval card, which
  names the screen as the caller ("docs screen wants to run
  search_pages") and shows the input; Always allow works per tool as for
  any MCP tool. The person's saved Always allow and the project's deny
  rules count; the task's access level does not (it trusts the agent, not
  a page).
- While the window stays open, a screen whose session ended says
  **Closed** in its head and its calls fail. After a reload or restart,
  old rows show the text result as today. The phone and windows of a
  project on another computer show text.
- Nothing to turn on: a server the person turned on in Skills and
  instructions > Tool servers brings its screens. Its row there lists the
  tools only a screen calls (with switches like the others) and the hosts
  its screens declared.

## How it works

### Ovra holds the connection to the project's stdio servers

Today Claude starts each turned-on server itself. From now on Ovra passes
every turned-on stdio server to Claude as an `sdk` server of the same name
(as it already does for `ovra` and extension servers), starts the server
process itself and relays Claude's `mcp_message`s to it. The tool names
Claude sees (`mcp__<server>__<tool>`) stay the same, so rules, per-tool
switches, Always allow and the activity log are unchanged.

- **Containment.** The command line is wrapped by `contained()` (with its
  no-sandbox and Full access branches), with the session's sandbox profile
  but **without the agent's own state** (`agent_state: None`): the server
  no longer gets Claude's login files or provider keys, which a child of
  `claude` got (a tightening). Same netproxy, environment allowlist and
  protected paths. The definition's literal `env` entries are set as
  Claude set them; `${VAR}` is never expanded. The working folder is the
  session's. On Linux it is a second bubblewrap, so its `/tmp` is not
  `claude`'s.
- **Lifetime.** One process per session per server, started with the
  session, stopped with it (the whole process group, a Job object on
  Windows). Claude's `initialize` waits up to 60 s for the server's (an
  `npx -y` download).
- **Ovra is the client.** Its `initialize` declares the UI extension
  (`extensions["io.modelcontextprotocol/ui"].mimeTypes:
  ["text/html;profile=mcp-app"]`) and roots. From the server: `roots/list`
  is answered with the work folder; `sampling` and `elicitation` are
  refused; notifications are dropped (so a `tools/list_changed` is not
  seen until the next session).
- **Ids.** Ovra's own requests use ids of their own (`ovra-<n>`); the
  relay maps answers back to whoever asked.
- **The model's view.** `tools/list` without the tools whose
  `_meta.ui.visibility` leaves out `"model"`; a `tools/call` from Claude to
  such a tool is refused.
- **Matching a call to its row.** The relay keeps each finished
  `tools/call` of a tool with a screen (its 16 newest); the `PostToolUse`
  hook then gives `tool_use_id`, tool and input, and takes the oldest kept
  call of the same tool and input. Ovra then reads the screen
  (`resources/read`, 30 s at most) and emits `apps.shown`. Ovra's own
  requests of a server (the page, a screen's calls) wait 30 s at most.
- **HTTP servers** stay with Claude in this version and show text.

### The screen's page

`resources/read` of the `ui://` URI, `text/html;profile=mcp-app` only, at
most 2 MiB, is served by Ovra's own page server on loopback: **one origin
per session and server** (its own listener, at most 16 at once, closed
with the session), a random path per screen, `GET` only, `Host` checked,
nothing else served (so no service worker). Headers:

- `Content-Security-Policy` from the resource's `_meta.ui.csp`:

  ```
  default-src 'none'; script-src 'self' 'unsafe-inline' <R>;
  style-src 'self' 'unsafe-inline' <R>; img-src 'self' data: <R>;
  font-src 'self' <R>; media-src 'self' data: <R>;
  connect-src <C or 'none'>; frame-src 'none'; object-src 'none';
  base-uri 'self'; form-action 'none'; frame-ancestors <Ovra's UI origins>
  ```

  `R` = `resourceDomains`, `C` = `connectDomains`. A host is taken only if
  it matches `^https://(\*\.)?[a-z0-9-]+(\.[a-z0-9-]+)+(:[0-9]{1,5})?$`
  and is no IP literal, `localhost`, `.localhost`, `.local`, or a wildcard
  over one label (`https://*.com`); at most 32 hosts. Anything else is
  dropped and the screen runs without it. `frameDomains`,
  `baseUriDomains`, `permissions` and `domain` are not honoured.
- `X-DNS-Prefetch-Control: off`, `Referrer-Policy: no-referrer`,
  `Clear-Site-Data: "storage"` (a port used again never hands one
  server's storage to another), `Cache-Control: no-store`.

The UI frames it as `<iframe sandbox="allow-scripts allow-same-origin
allow-forms" referrerpolicy="no-referrer">` with no `allow` features. The
MCP Apps spec asks a web host for a separate-origin "sandbox proxy"
frame; Ovra serves the screen itself from a separate origin, with the
CSP as a header, which does the same, and refuses `ui/notifications/
sandbox-*` messages. The app's window CSP already allows frames only from
`http://localhost:*` and `blob:` (ADR 0008); in a browser tab the daemon
now sends the same `frame-src` for the UI page (a tightening, own
commit), so a screen cannot navigate its frame to the web there either. A
second `load` of a frame (it navigated away) closes it.

### The bridge

- The UI accepts a message only if `event.source` is the frame's window
  and `event.origin` its origin, and it is JSON-RPC 2.0 with a method in
  this list: `ui/initialize`, `ui/notifications/initialized`,
  `ui/notifications/size-changed`, `ui/message`, `ui/open-link`,
  `tools/call`, `resources/read`, `ping`. It posts only to that origin,
  nothing before `initialized`, and `ui/resource-teardown` before it
  removes a frame by the person's press (Reload, Hide screen), and keeps
  the frame until the screen answers or 500 ms pass; a frame that folds
  or a conversation that closes goes without it.
- `hostContext` carries only theme, the frame's width and
  `displayMode: "inline"`; host capabilities `openLinks`, `serverTools`,
  `serverResources`. No paths, names or logging.
- `tools/call` and `resources/read` go to the core as `apps.call`. The
  core, not the UI, checks that the screen belongs to that session and
  server and is open, rebuilds the request from `name` + `arguments` or
  `uri` only, checks the tool against its own `tools/list` (`"app"` in its
  visibility, not off by the person's switch), then decides in this
  order: deny rules of Claude's settings (the person's, the account's
  and the project's: `mcp__srv`, `mcp__srv__tool`, `mcp__srv__*`) and
  of the project's policy refuse; input naming keys or Ovra's data asks
  with no rule offered; a saved Always allow runs it where saved answers
  count; otherwise the approval card asks. Hooks do not run for these
  calls. Each call is in the activity log, marked as the screen's.
  A declared wildcard host may cover a whole public suffix
  (`https://*.co.uk`); the person sees the list before the page runs.
- Per session and server: at most 4 calls at once and 30 a minute; a
  result posted to the screen is at most 1 MiB.

## Protocol (`apps.*`, own first commit)

- `apps.shown` (event) carries a screen: `{id, session, tool_use_id,
  server, tool, url, ask_first, hosts, closed}`. `id` is Ovra's id for
  that frame; `ask_first` says the page waits for the person's "Show
  screen" press; `hosts` are the outside hosts its page may reach, as the
  person sees them (at most 32, the same list the header holds).
- `apps.list {session}` → the session's screens (its newest 50; 500 in
  all), so a reopened conversation finds them again.
- `apps.data {session, screen}` → `{input, result}` (the call's arguments
  and the server's result with `structuredContent`; each is dropped over
  1 MiB).
- `apps.call {session, screen, method, params}` → `apps.called` with the
  server's result, or an error. Every call counts against the limit (4 at
  once, 30 a minute per session and server), also one the person refuses;
  a call whose session ended while the person was asked runs nothing.
- `apps.closed` (event) `{session}` when the session's servers stop; its
  screens stay listed as closed, and their pages are no longer served.
- A screen's card carries the reason kind `screen`: the phone does not
  answer it, as it never shows the screen. The activity log notes each
  decided call "Asked by the screen of <server>".

## Security

- **Loosening the owner accepted, said plainly.** A screen's scripts run
  in Ovra's window. They can send what the server hands them (anything
  the server's process can read) to the hosts they declared, from the
  window, outside the netproxy and not listed under Network. Scripts in a
  page can also reach other hosts in ways no CSP covers (WebRTC, DNS),
  and make GET requests to other `localhost` services, and they share
  `localhost` cookies with the project's dev pages. That is why a screen
  runs by itself only where the agent's network is already open, and
  needs the person's press where it is limited.
- Everything else stays: the server's process is contained as before
  (tighter, without Claude's login), the screen's calls go through Ovra's
  checks and the card, and it gets no camera, microphone, location or
  clipboard reading.
- Needs the independent reviewer at each code step (agent-runtime launch
  and relay, the page server, the policy, the frame bridge).

## Steps

1. Spec + ADR 0041 (this).
2. Protocol `apps.*` (core + UI), `AppPages` trait and fake; daemon
   `frame-src` header.
3. Relay of stdio servers in `crates/agent-runtime` (client with the UI
   extension, ids, visibility, matching, lifetime).
4. Page server in `crates/servers`; core: screens, `apps.call` policy,
   rate limits, activity log.
5. UI `ui/src/apps/`: frame, bridge, Show screen / Show as text; Tool
   servers row additions.
6. e2e with a fake server that has a screen; reviewer; README and guide.
