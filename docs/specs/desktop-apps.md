# Agents drive desktop apps they launched (item 30)

Status: building (2026-12-06). Owner took item 30 behind a switch and a
first-try card (agent tools by domain, 2026-12-06); the shape below (both
kinds, crate `ovra-desktop`, only apps the agent launched, switch off by
default) was decided 2026-12-06 with the owner able to choose otherwise.

## What it is for

An agent builds a desktop app (Electron, Tauri, a native Mac app) and
needs to see it run: open it, read what is on screen, click, type, take a
screenshot, close it. Today it can only do that for web pages, in its own
browser.

## Two kinds of app

- **Web-view apps** (Electron; Tauri and other WebView2 apps on Windows):
  driven over the Chrome DevTools Protocol, like the agent's browser.
  Electron gets `--remote-debugging-pipe`, so no port is open; WebView2
  gets `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=0`
  and Ovra reads the port it chose from the app's `DevToolsActivePort`
  file in the user data folder Ovra gives it, on `127.0.0.1` only. The
  page tools reuse `ovra-browser`'s CDP client and page snapshot.
- **Native Mac apps** (SwiftUI, AppKit, also macOS Tauri/WKWebView):
  driven through the Accessibility API of that one process. Ovra needs
  the Accessibility permission once; the first time, the card says so
  and one press opens the right System Settings pane.

Linux native apps (AT-SPI) are not in this step.

## Only apps the agent launched

The agent never reaches an app the person runs. Every tool names an app
by the id `desktop_launch` answered, and Ovra keeps the process it
started: CDP talks to that child's pipe or port, and the Accessibility
tree is read from that child's pid only. An app that ends, or that the
agent closes, is forgotten. All of the session's apps close when the
session ends and when Ovra quits (each is a child in its own process
group, as in `ovra-tunnel`).

## Tools

A new tool group `desktop` (prefix `desktop_`), worker only, refused in
research and planning sessions:

- `desktop_launch {command, cwd?}`: a program in the agent's work dir
  (its build output, such as `dist/mac/App.app` or `node_modules/.bin/
  electron .`) or an installed app by its bundle path. No shell; a shell
  or script interpreter as the program (`sh`, `bash`, `cmd`, `powershell`,
  `python`, `osascript`, `env`, ...) is refused. Answers `{app, name,
  kind}`. At most 3 apps a session.
- `desktop_snapshot {app}`: the windows and their elements with refs, in
  the browser snapshot's format.
- `desktop_click {app, ref}`, `desktop_type {app, ref?, text}`,
  `desktop_key {app, key}`.
- `desktop_screenshot {app}`: a window's picture (CDP screenshot, or the
  window's own capture on a Mac).
- `desktop_close {app}`.

## Who decides

An app the agent launches runs outside the sandbox with the person's
rights, and on a Mac with Ovra's Accessibility permission, so this is
off until the person says so, as public links are (`tunnels.md`):

- The first `desktop_launch` in a project shows a card: "Let the agent
  run and use <program>?" with the reason "It runs as you, outside the
  sandbox, until the agent closes it." Allow runs this one; **Always
  allow** saves the project rule `DesktopApps` (the switch). Deny tells
  the agent no.
- A `DesktopApps` deny rule wins, then ask (a card each time), then
  allow; the rule has no match. Bypass skips the card, never a deny.
- Each launch (command and folder) and close goes to the audit log.
- Said plainly: with the switch on, agents of the project may run
  programs as the person outside the sandbox. Refusing shells keeps it to
  apps, but an app is code too.

The person sees the session's running apps in its Activity and can stop
each one there.

## Protocol and service

`desktop.*` (`crates/core/src/protocol/desktop.rs`): `desktop.list
{project}`, `desktop.close {project, id}`, event `desktop.changed`.
`DesktopApps` in `services.rs` (launch, snapshot, act, screenshot,
close), a fake, and `crates/desktop` (`ovra-desktop`, allowed to use
`ovra-core` and `ovra-browser`).

## Steps

1. Protocol, trait, fake, core rules and tools (tested with the fake).
2. `ovra-desktop` web-view apps over CDP (Electron first; WebView2 on
   Windows).
3. Native Mac apps through Accessibility (needs a Mac to verify).
4. Activity list with Stop.

## Not in this step

Apps the person started, Linux AT-SPI, iOS (the simulator tools cover
it), recording, drag and drop.
