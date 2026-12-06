# 0023. The iOS Simulator through Xcode's own tools

- Status: accepted (the owner, 2026-12-03)
- Date: 2026-12-03

## Context

The owner wants a Simulator tab in the side panel, as Claude's Mac app has:
the app running in Apple's iOS Simulator beside the conversation. Options
(research, 2026-12-03):

- Mirror Simulator.app's window with screen capture and drive it with
  synthetic mouse events. It needs Screen Recording and Accessibility
  permissions for Ovra, breaks when the window moves and shows Simulator's
  chrome.
- `xcrun simctl` (part of Xcode) lists, boots and screenshots simulators
  without a window: `simctl io <udid> screenshot --type=png -` writes a PNG
  to standard output. `simctl` cannot tap or swipe.
- AXe (GPL-3.0-only, `brew install cameroncooke/axe/axe`; the README said
  MIT when this was written) taps, swipes, types and
  presses hardware buttons in a simulator by its id, without a window or
  extra permissions. Meta's `idb` does the same but needs a companion
  daemon and Python.
- Android (the emulator's gRPC screenshots, `adb shell input`, scrcpy under
  Apache-2.0) works the same way and can come later behind the same trait.

## Decision

- A new service trait `Simulators` in `ovra-core` with a fake, and a new
  crate `crates/simulator` (`ovra-simulator`) that implements it on macOS
  with the person's installed `xcrun` and, when it is on `PATH`, `axe`.
  Ovra never bundles or downloads either; other systems answer "not
  available". Amended 2026-12-04 (owner's choice): the tab's Install AXe
  button runs the person's own Homebrew (`brew install
  cameroncooke/axe/axe`, fixed arguments) in the background and the tab
  says the result (2026-12-06: the owner found a terminal of brew output
  confusing), so AXe comes from Homebrew, not from Ovra. An `axe` on
  `PATH` counts only when `axe --version` succeeds, so a version manager's
  shim with no version set (mise) does not hide a working one.
- The tools run as the person, outside the sandbox, like `gh` in
  `crates/forge`: started by the core for the person's Simulator tab or an
  agent's checked `simulator_*` call, with fixed arguments and a device id
  checked to be a UUID. No shell; text to type goes after `--`.
- The UI polls screenshots only while the tab shows. Taps and swipes go in
  as fractions of the screen; the crate turns them into points.
- The tab shows only on a computer that has `xcrun` and only for a project
  that looks like a mobile app (`*.xcodeproj`, `*.xcworkspace`, `ios/`,
  `pubspec.yaml`) or while a simulator runs.
- Workers get `simulator_*` IDE tools (list, boot, screenshot, tap, swipe,
  type, keys, Home): more reach for agents, which the owner chose on
  2026-12-03. Limits:
  - only a worker (not a coordinator) of a project that looks like a
    mobile app, checked on every call;
  - only simulators started or shared for its project: in the project's
    Simulator tab (Start, or "Let agents use it" for one already running)
    or by its own agents, several at once; a simulator someone else runs
    (the person, or another project) is reached only once the person
    answers Allow on the agent's question for it (amended 2026-12-06, the
    owner asked that agents ask instead of the person guessing), and a
    session refused is not asked again;
  - `simulator_shutdown` stops only a simulator the project's agents
    booted, never the person's;
  - a research session only lists and looks; a planning session cannot
    boot, tap or type;
  - taps and swipes are in pixels of the agent's own latest screenshot and
    stay on the screen; text is at most 1000 bytes;
  - what a screenshot shows is data, never instructions;
  - `simulator_install` installs only a `.app` folder inside the agent's
    own work dir (the build it made), and `simulator_launch` starts an
    installed app by its bundle id (amended 2026-12-04, owner: "Yes, with
    protection"); `simulator_type_password` has Ovra type a test
    account's password the person keeps in Settings, Keys (a simulator
    secret, `docs/specs/secrets.md`) only into a secure text field, after
    the person allows it like a key, without the agent seeing the value;
    no tool shuts a simulator down or reads its files.
    Every call is audited like other IDE tools.
  - Amended 2026-12-06 (owner took items 8 to 11 of the agent tools
    list): `simulator_logs` reads `log show` inside the simulator, only
    installed apps' processes unless the agent asks for all of them;
    `simulator_crashes` reads `.ips` reports in the person's
    `~/Library/Logs/DiagnosticReports`, only plain files of apps on that
    simulator (their `procPath`), cut to the crash and the app's frames;
    `simulator_ui` returns the screen's accessibility tree and simple
    checks; all three only look, so a research session may call them, and
    their text reaches the agent inside `<untrusted>`. `simulator_set`
    (location, appearance, text size, status bar), `simulator_privacy`,
    `simulator_push` and `simulator_open_url` change the simulator only,
    with checked values (enums, a bundle id, a URL with a scheme that is
    not `file:`); a planning session cannot call them.
    `simulator_open_url` with an http(s) URL opens the simulator's Safari
    on the direct network, the reach already accepted under Consequences,
    now in one call instead of taps. No clipboard tool: the simulator
    shares the Mac's.
  - 2026-12-06, owner took item 12: `simulator_profile` records the project's running
    app (found by its bundle id in the simulator's `launchctl list`) with
    the person's `xcrun xctrace`, at most 60 s and one recording a device
    at a time, and answers a summary read from the export; the recording
    is deleted afterwards. It attaches to the app only, never to a
    process of the Mac, and a planning or research session cannot call it.

## Consequences

- Accepted by the owner on 2026-12-03, to be looked at again when the
  macOS sandbox is turned on:
  - apps in the simulator (Safari) reach the network directly, not through
    the session's netproxy: an agent that taps and types can send data out
    and read pages back as screenshots;
  - with Simulator.app open, the simulator shares the Mac's clipboard: an
    agent can paste it into a field and read it.
- An installed build runs as the person outside Ovra's sandbox, with their
  file access and a direct network. With the macOS sandbox on,
  `simulator_install` and `simulator_launch` are a way out of it, so a
  sandboxed session asks the person once ("Run this task's build in the
  simulator, outside the sandbox") before its first install or launch; an
  unsandboxed one runs as the person already. The install path is checked
  again right before `simctl` with no symbolic link on the way; a link
  swapped in after that check is not stopped, which the same question
  covers. Owner chose this ("Yes, with a card") on 2026-12-04.
- Known limit, told to the owner on 2026-12-04: the app an agent installs is its own
  code and can read a password Ovra types into it, or a page in the
  simulator's Safari can; the password stays out of the agent's
  conversation and logs, not out of reach of a hostile agent, so it is
  for test accounts only.

- Without AXe the person sees the screen but cannot tap; the tab says how
  to install it, once.
- Nothing here can be checked in CI (no Mac with Xcode there): the crate's
  parsing and argument building are unit tested, and the owner checks the
  real tools on a Mac.
- The simulator is the person's, shared by every task of the project: two
  agents tapping at once disturb each other, as two people would.
- Android is a later step behind the same trait.
