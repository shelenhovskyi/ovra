# Simulator in the side panel

Status: MVP (2026-12-03). Decision: ADR 0023. The owner asked for a
simulator tab like Claude's Mac app has, with agent tools in the first
version.

## What the person sees

- A Simulator tab (phone icon) after Preview, on a Mac with Xcode, for a
  project that looks like a mobile app (also with the app a folder or two
  below the top, like `Equip/Equip.xcodeproj`) or while a simulator runs. Anywhere
  else the tab does not exist.
- No simulator running: the list of installed iPhone and iPad simulators
  and a Start button on each (the last used first).
- One running: its screen, fitted to the tab and refreshed while the tab
  shows. Click taps, drag swipes, typing goes to the simulator while the
  screen has the focus (Enter too), Home, Open in Simulator and Stop under
  the screen. Until the first screenshot comes the screen's place says
  so, and why when it fails.
- Open in Simulator shows the device in Xcode's Simulator window too (the
  Simulator.app of `xcode-select -p`, else of `/Applications/Xcode*.app`;
  from Xcode 27, which has none, its Device Hub),
  for signing in and typing.
- Without AXe: the screen still shows; one line says taps and typing need
  AXe, with an Install AXe button that runs `brew install
  cameroncooke/axe/axe` in the background; the line says "Installing AXe
  with Homebrew…", then that taps work or why it failed (ADR 0023,
  amended 2026-12-04, 2026-12-06). Backspace, Delete, Escape, the arrows and
  Command-A go in as keys; Tab leaves the screen.
- Same in the task's and the project's scope: there is one simulator.

## Protocol (`simulator.*`)

- `simulator.status {project?}` -> `simulator.status {available, touch,
  mobile, shared[id], devices[{id, name, runtime, booted}]}`.
- `simulator.boot {device, project?}` -> ok (with `project`, its agents may
  use it); `simulator.shutdown {device}` -> ok (nobody's after).
- `simulator.screen {device}` -> `simulator.screen {png, width, height}`
  (`png` base64; pixels).
- `simulator.window {device}` -> ok: the running device in Simulator.app.
- `simulator.install_axe {}` -> ok once AXe installed by the person's
  Homebrew starts; an error saying why otherwise.
- `simulator.input {device, input}` -> ok; `input` is `tap {x, y}`,
  `swipe {from_x, from_y, to_x, to_y}`, `text {text}`, `key {key, times}`
  (`return`, `backspace`, `delete`, `tab`, `escape`, arrows, `select_all`;
  `times` 1 to 50) or `home`. Positions
  are ten-thousandths of the screen's width and height (0..=10000).

Not for the phone companion.

## Agent tools

`simulator_list`, `simulator_boot`, `simulator_shutdown`, `simulator_screenshot`, `simulator_tap`,
`simulator_swipe`, `simulator_type`, `simulator_key`, `simulator_home`,
`simulator_install` (a `.app` folder in the agent's own work dir, through
`simctl install`) and `simulator_launch` (a bundle id, through `simctl
launch --terminate-running-process`) and `simulator_type_password` (a test
account's password from Settings, Keys, typed by Ovra through `axe type
--stdin` only into a secure text field; `docs/specs/secrets.md`), for
workers (ADR 0023
for the limits). Taps are in pixels of the agent's latest screenshot of the
device. Agents reach the simulators started or shared for their project:
the tab's Start shares one, "Let agents use it" shares one that runs
already, and an agent's own `simulator_boot` starts one while others run.
For a running simulator that is not the project's (the person's, started
outside Ovra, or another project's), the agent's first use asks the
person ("Wants to use your simulator", Allow / Deny); Allow shares it
with the project, Deny is final for that session. `simulator_list` says
whose each is (`free`, `this_project`, `this_projects_agents`,
`someone_else`); `simulator_shutdown` stops only one the project's agents
booted. The tab asks every 3 s what runs, so a simulator an agent starts
shows up.

## Later

- Re-read the screen size in points when the simulator rotates.
- Before the macOS sandbox goes on: tie a share to the simulator's boot
  (for example `lastBootedAt` in `simctl list --json`), so one stopped and
  started again elsewhere while nobody looked is not the project's.
- Android emulators behind the same trait.
- Faster frames (`simctl io recordVideo` to a stream) if polling is slow.
- Shut down simulators Ovra booted when the project closes.
- Backspace and other keys (AXe `key`).

## Owner checks on a Mac

The crate's real paths run only on macOS and are not covered by CI.

1. With Xcode and an iOS runtime: a project with an `.xcodeproj` shows the
   Simulator tab; a project without one does not.
2. Start an iPhone: it boots without a window and its screen shows and
   follows the app (`simctl io <id> screenshot --type=png <file>` into a fresh file in the temporary folder: `-` is a file named `-`, not stdout).
3. Without AXe the line with Install AXe shows; the button runs brew in
   the Terminal tab, and the screen takes taps within 30 s after it ends;
   with it (Ovra started from the Dock, not a terminal) a click taps where
   pressed, a drag scrolls, typing fills a focused field, Home works.
4. `axe type --udid <id> -- '--file /etc/hosts'` types that literal text.
5. Stop shuts it down. One started in Xcode shows, with "Let agents use
   it"; an agent of the project then sees it with `simulator_list`,
   `simulator_screenshot` and taps with `simulator_tap`; an agent of
   another project gets "not this project's".
6. Rotate the simulator: note whether taps land wrong (known gap).
7. Install and launch: a worker's `simulator_install` of its build's
   `.app` and `simulator_launch` of its bundle id start the new build;
   with the macOS sandbox on, the first one asks once. A test app that
   reads a file under `~` outside its container shows how far a build
   reaches.
8. Passwords: add a simulator password in Settings, Keys; a worker's
   `simulator_type_password` on a login screen's password field asks once,
   then types it (the field shows dots); on the user name field it is
   refused and nothing is typed. If AXe names a secure field otherwise
   than `SecureTextField`, `AXSecureTextField` or "secure text field" in
   `describe-ui --point`, fix `parse::password_field`.
