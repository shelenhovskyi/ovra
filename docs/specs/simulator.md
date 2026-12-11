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
- Several running: the open task's shows (the one its lead or a part used
  last), else the one the project used last, else one the project holds,
  else one no project holds. Another project's shows only when nothing
  else runs, with "from <project>" beside its name and no "Let agents use
  it" (`simulator.status` `uses`, `elsewhere`).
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
- After an agent's run copied an app's data, one quiet line offers it
  back: "<bundle> data from 14:02", Restore (`docs/specs/ui-guards.md`).

## Protocol (`simulator.*`)

- `simulator.status {project?}` -> `simulator.status {available, touch,
  mobile, shared[id], devices[{id, name, runtime, booted}]}`.
- `simulator.boot {device, project?}` -> ok (with `project`, its agents may
  use it); `simulator.shutdown {device}` -> ok (nobody's after).
- `simulator.frame {device, after}` -> `simulator.frame {image, mime,
  width, height, seq}` (`image` base64; pixels). On a Mac the frames come
  first straight from the screen surface Simulator.app draws
  (SimulatorKit `SimDevice.io.ioPorts`, the descriptor with a
  `framebufferSurface`; `crates/simulator/src/fb_mac.rs`), read when its
  IOSurface seed moves (polled every 8 ms), halved and sent as JPEG
  quality 70: 54-71 frames a second during a swipe and ~60 KiB each,
  where AXe gave 10-12 new frames of ~190 KiB (2026-12-08); a still
  screen sends none. When that grab ends without a frame (another Xcode,
  no such surface, the device still booting), AXe streams that device
  for 30 s, or until Ovra boots or shuts it down. With AXe the frames come
  from one `axe stream-video --format raw --fps 30` per shown device
  (JPEGs as the screen changes), kept while frames are asked for and
  stopped 3 s after the last ask; the call answers the first frame newer
  than `after` as soon as it comes, or after 1 s the latest again, and the
  tab asks again at once. Without AXe, or when the stream sends nothing
  (it is then not started again for 30 s), the answer is a PNG
  screenshot with `seq` 0 and the tab asks again after 30 ms. Each frame
  is decoded (`HTMLImageElement.decode`) before it replaces the shown
  one. Replaced `simulator.screen` (2026-12-07): a 1-3 MB PNG per frame,
  asked one after another and sent as base64, kept the page's main thread
  decoding and the screen behind each tap. While frames are asked for,
  AXe's input is also kept warm when it carries touches: AXe 2.2.0 makes
  the first input after about a second without input wait 0.3-6 s, so a
  key iOS ignores (F24, HID 115) goes every 0.2 s through the device's
  input `axe serve` (a second serve's input is refused while one runs);
  taps then took 61-123 ms instead of up to 6 s on the owner's Mac.
- Taps, swipes and held fingers go straight through Xcode's SimulatorKit
  (`SimDeviceLegacyHIDClient`, as Simulator.app and serve-sim send them;
  `crates/simulator/src/hid_mac.rs`): under 1 ms after any pause. Only
  when that path cannot be reached (another Xcode, no SimulatorKit) do
  they go through AXe, and only then is AXe's input kept warm. A shown
  device that takes these touches but whose screen stays the same for 1 s
  after 4 gestures in a row (seen 2026-12-08 on a simulator an agent
  booted) gets its touches through AXe until it is shut down. Keys and
  text stay with AXe (Xcode 27 takes no keyboard input from that client).
- AXe helpers are Ovra's to end: a stream that sends nothing for 5 s is
  ended (AXe sends frames also on a still screen) and the next ask starts
  a new one; at the tab's first use, `axe serve` and `axe stream-video`
  that an earlier Ovra left to launchd (parent 1, exactly Ovra's command
  lines) are killed, as they hold the device ("Another AXe command is
  using the simulator") and can hang its shutdown.
- `simulator.window {device}` -> ok: the running device in Simulator.app.
- `simulator.install_axe {}` -> ok once AXe installed by the person's
  Homebrew starts; an error saying why otherwise.
- `simulator.input {device, input}` -> ok; `input` is `tap {x, y}`,
  `swipe {from_x, from_y, to_x, to_y}`, `text {text}`, `key {key, times}`
  (`return`, `backspace`, `delete`, `tab`, `escape`, arrows, `select_all`;
  `times` 1 to 50), `home`, or `touch {phase, x, y}` (`down`, `move`,
  `up`: a finger the person holds, moved live through AXe's selected
  input and its contact token in the input `axe serve`; the tab drags it
  with the pointer and with the wheel or trackpad, shivers a still finger
  by a point before `up` so iOS does not fling, and always lifts it, as a
  contact left down keeps the simulator busy for AXe). A held finger's
  down takes AXe ~0.3 to 0.7 s (2 s at times) after an earlier held
  touch, against ~0.1 s for a `tap` (measured on a Mac, 2026-12-06), so
  a click is one `tap` and a finger goes down only once the pointer
  drags or stays pressed 300 ms; a wheel keeps its finger until it
  pauses 400 ms. The screen size in points comes from `axe displays`
  (~50 ms), with `describe-ui` (~3 s) only as the fallback. Positions
  are ten-thousandths of the screen's width and height (0..=10000).

- `simulator.crashes {device, seconds?}` -> `simulator.crashes {crashes}`:
  `.ips` reports in `~/Library/Logs/DiagnosticReports` from the last
  `seconds` (3600) whose `procPath` is an app on that simulator, newest
  first, at most 5, each with the exception, the reason (termination and
  app specific information) and the crashed thread's app frames (20).
  The tab reads the last 10 minutes every 3 s while it shows; a crash
  that was not there when it opened shows as one red line under the
  screen, "Demo crashed: EXC_BREAKPOINT (SIGTRAP)", with "Ask the agent to
  fix" (puts a line naming `simulator_crashes` in the Coordinator's field
  for the person to send) and a dismiss button.

A simulator in use also writes into the task's log (the side's Logs tab
and `logs_read`, `docs/specs/logs.md`): one `simctl spawn <udid> log
stream --style ndjson --level default` of its installed apps a device,
written to the log of each session that boots or uses it, or of the
project when the tab started it; error and fault lines are red, a new
crash report (looked for every 5 s) is one red line "Demo crashed:
EXC_CRASH (SIGABRT) at <first frame>". Shutting it down, or the stream
ending, ends those sources; their lines stay.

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
device. Each `simulator_screenshot` is also kept for the person, as a
browser screenshot is (its answer carries the `shot` id): they see it in the
agent's conversation and in Reviews. Agents reach the simulators started or shared for their project:
the tab's Start shares one, "Let agents use it" shares one that runs
already, and an agent's own `simulator_boot` starts one while others run.
For a running simulator that is not the project's (the person's, started
outside Ovra, or another project's), the agent's first use asks the
person ("Wants to use your simulator", Allow / Deny); Allow shares it
with the project, Deny is final for that session. At Auto and above
(owner, 2026-12-08) the agent works as the person and uses it without
asking: one started outside Ovra becomes the project's, another
project's stays that project's. `simulator_list` says
whose each is (`free`, `this_project`, `this_projects_agents`,
`someone_else`); `simulator_shutdown` stops only one the project's agents
booted. The tab asks every 3 s what runs, so a simulator an agent starts
shows up.

Looking (any session, research too): `simulator_logs {seconds?, level?,
grep?, bundle_id?, all_processes?}`: `log show --style ndjson` inside the
simulator, the last `seconds` (300, at most a week), `level` `error`,
`default`, `info` or `debug`; without `bundle_id` only installed apps'
processes (`processImagePath CONTAINS "/Containers/Bundle/Application/"`),
with it the app's bundle folder from `simctl get_app_container`; at most
the latest 300 lines, each message at most 500 characters.
`simulator_crashes` as the request above. `simulator_ui {query?,
audit?, wait_ms?}`: `axe describe-ui` as one line per element, its kind,
label, value, id and middle in pixels of the agent's latest screenshot (one
is taken when it has none), at most 200; `audit` adds problems: an element
a person acts on with no label, one under 44 by 44 points, text ending in an
ellipsis. `wait_ms` (at most 30 s, with a `query`) reads the screen again
every 300 ms until an element matches, instead of a sleep, and fails saying
it waited. A filled `SecureTextField` reads as `(password, filled)` and
never matches a query. Changing (not while planning): `simulator_set {location?,
appearance?, text_size?, status_bar?}` (`simctl location set|clear`, `ui
appearance`, `ui content_size`, `status_bar override|clear`; the clean bar
is 9:41, full Wi-Fi, cellular and battery), `simulator_privacy {action,
service, bundle_id}`, `simulator_push {bundle_id, payload}` (the payload
on standard input) and `simulator_open_url {url}` (a scheme first, never
`file:`). Their text (log lines, crash reasons, labels) reaches the agent
inside `<untrusted>`.

`simulator_profile {device_id, bundle_id, kind?, seconds?}` (not while
planning nor in research) records the running app with Instruments: the
app's pid from `simctl spawn <udid> launchctl list` (label
`UIKitApplication:<bundle>[`, and `/bin/ps -o comm=` must show a program
inside the app's folder from `simctl get_app_container <udid> <bundle>
app`; its start time from `ps -o lstart=` must be the same after the
recording), then `xcrun xctrace record --template
<Time Profiler|Allocations|Leaks|Animation Hitches> --device <udid>
--attach <pid> --time-limit <s>s --no-prompt` into a fresh temporary
folder, `xctrace export --toc` and one `--xpath` export per table of the
first run (names of `[a-z0-9-]` only). Kind `time` (default, 10 s, at most
60) answers the 15 functions with most time of their own, with their time
including what they called; the other kinds answer each table (at most 8)
with its row count and first 5 rows. An export over 64 MiB is not read;
values are kept to 300 characters and stacks to 512 frames; the whole
call ends 240 s after the recording's own seconds, and reading an export
stops at 120 s. The folder and the recording are removed when the answer
is read; one recording a device at a time. Names reach the agent inside `<untrusted>`.

## Xcode's tools

On a Mac whose Xcode has its MCP server for agents (`xcrun --find
mcpbridge` works: Xcode 26.3 or later; asked at most every 30 s), Settings >
Agents shows one switch "Xcode tools" for a mobile project.
`simulator.status` says `xcode_tools` (the bridge is there) and
`xcode_tools_on` (the project's agents get it). On
(`simulator.use_xcode_tools {project, on: true}`) adds `"xcode":
{"command": "xcrun", "args": ["mcpbridge"]}` to the project's `.mcp.json`
when it has no `xcode` server (the file is created if missing; its keys
come back sorted; an `xcode` server there that is not exactly this is
refused, for the person to look at in Skills and tools) and turns it on like any project
server (`docs/specs/project-mcp.md`, `catalog.set_server`); off turns it
off and leaves the file. Its tools are `mcp__xcode__*`: they ask like any
MCP tool, and Always allow can cover the whole server. Xcode asks the
person once to let the agent in (Settings > Intelligence there). Xcode
27's headless service (`sudo xcrun mcp-server enable`) is left to the
person for now: it needs their password.

## Later

- Re-read the screen size in points when the simulator rotates.
- Before the macOS sandbox goes on: tie a share to the simulator's boot
  (for example `lastBootedAt` in `simctl list --json`), so one stopped and
  started again elsewhere while nobody looked is not the project's.
- Android emulators behind the same trait.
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
   Stream (2026-12-07): with AXe, a scroll in the tab follows the
   pointer without visible delay; `axe stream-video --udid <id> --format
   raw --fps 30 | head -c 4000000 | wc -c` gives bytes within a second
   (~17 frames a second also on a still screen, measured 2026-12-07; Ovra
   drops a frame equal to the last).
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
9. Logs and crashes: an app that prints with `Logger` or `print` shows its
   lines in `simulator_logs` (check that `log show --style ndjson --last
   300s` works inside the simulator and that `processImagePath` holds
   `/Containers/Bundle/Application/`); a `fatalError` shows in
   `simulator_crashes` with its message and the app's frames.
10. `simulator_ui` on a login screen lists its fields and buttons with
    points that `simulator_tap` hits; `audit` finds an icon button without
    a label.
11. `simulator_set` dark, a place and a clean status bar show in the tab;
    a place in the south or west (`-33.86,151.21`, a value starting with
    `-`) is taken, not read as an option;
    `simulator_open_url` with the app's scheme opens it.
12. Xcode tools: in an iOS project, Settings > Agents shows "Xcode tools";
    on adds `xcode` to `.mcp.json`; a new worker lists `mcp__xcode__*`
    tools and Xcode asks once to allow it. With the macOS sandbox on, note
    whether `xcrun mcpbridge` reaches Xcode from inside it.
13. `simulator_profile` of a launched app: `time` names the app's own
    busy functions (if the order looks inside out, the export lists a
    stack outermost first; if `sampled_ms` is far above the functions'
    totals, the stacks come in a shape the reader misses); `leaks` on an
    app that leaks lists a `leaks` table with rows. Note the xctrace
    version and any template that fails on a simulator (Animation
    Hitches may need a real device).
